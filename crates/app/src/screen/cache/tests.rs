use super::*;

fn draw(cache: &mut RenderCache, view: &KeyView, calls: &mut usize) -> Arc<Vec<u8>> {
    cache
        .render(view, |view| {
            *calls += 1;
            Ok(vec![u8::from(view.blink), view.progress.unwrap_or(255)])
        })
        .unwrap()
}

#[test]
fn repeated_blink_phases_render_twice_and_reuse_the_same_encoded_images() {
    let mut cache = RenderCache::default();
    cache.set_revision(1, 0);
    let mut view = KeyView {
        label: "Larm".into(),
        style: "err".into(),
        blink_enabled: true,
        blink: true,
        ..Default::default()
    };
    let mut calls = 0;
    let mut rasterize = |view: &KeyView| {
        calls += 1;
        Ok(vec![u8::from(view.blink)])
    };
    let bright = cache
        .frame(std::slice::from_ref(&view), &[], &[], &mut rasterize)
        .unwrap()[0]
        .clone();
    let previous = vec![view.clone()];
    view.blink = false;
    let dark = cache
        .frame(
            std::slice::from_ref(&view),
            &previous,
            std::slice::from_ref(&bright),
            &mut rasterize,
        )
        .unwrap()[0]
        .clone();
    let mut previous = vec![view.clone()];
    let mut last = vec![dark.clone()];
    for _ in 0..100 {
        view.blink = !view.blink;
        let next = cache
            .frame(
                std::slice::from_ref(&view),
                &previous,
                &last,
                &mut rasterize,
            )
            .unwrap();
        assert!(Arc::ptr_eq(
            if view.blink { &bright } else { &dark },
            &next[0]
        ));
        previous[0] = view.clone();
        last = next;
    }
    assert_eq!(calls, 2);
    assert_ne!(bright, dark);
}

#[test]
fn layout_and_icon_revisions_force_fresh_images() {
    let mut cache = RenderCache::default();
    let view = KeyView {
        icon: Some("same-name.png".into()),
        blink_enabled: true,
        ..Default::default()
    };
    let mut calls = 0;
    assert!(cache.set_revision(1, 0));
    let first = draw(&mut cache, &view, &mut calls);
    assert!(!cache.set_revision(1, 0));
    assert!(Arc::ptr_eq(&first, &draw(&mut cache, &view, &mut calls)));
    assert!(cache.set_revision(2, 0));
    assert!(!Arc::ptr_eq(&first, &draw(&mut cache, &view, &mut calls)));
    assert!(cache.set_revision(2, 1));
    draw(&mut cache, &view, &mut calls);
    assert_eq!(calls, 3);
}

#[test]
fn hold_progress_second_press_selection_and_text_keep_their_own_images() {
    let mut cache = RenderCache::default();
    let mut view = KeyView {
        blink_enabled: true,
        ..Default::default()
    };
    let mut calls = 0;
    let idle = draw(&mut cache, &view, &mut calls);
    view.progress = Some(0);
    let start = draw(&mut cache, &view, &mut calls);
    view.progress = Some(50);
    let middle = draw(&mut cache, &view, &mut calls);
    assert_ne!(start, middle);
    view.progress = None;
    view.awaiting_second = true;
    draw(&mut cache, &view, &mut calls);
    view.awaiting_second = false;
    assert!(Arc::ptr_eq(&idle, &draw(&mut cache, &view, &mut calls)));
    assert_eq!(calls, 4);
    view.selected = true;
    draw(&mut cache, &view, &mut calls);
    view.sub = "Nytt besked".into();
    draw(&mut cache, &view, &mut calls);
    assert_eq!(calls, 6);
}

#[test]
fn lru_limit_evicts_old_images_and_keeps_recent_images() {
    let mut cache = RenderCache::default();
    let mut calls = 0;
    let mut view = KeyView {
        blink_enabled: true,
        ..Default::default()
    };
    for n in 0..=MAX_ENTRIES {
        view.label = n.to_string();
        draw(&mut cache, &view, &mut calls);
    }
    let before = calls;
    draw(&mut cache, &view, &mut calls);
    assert_eq!(calls, before);
    view.label = "0".into();
    draw(&mut cache, &view, &mut calls);
    assert_eq!(calls, before + 1);
}

#[test]
fn encoded_bytes_and_long_view_keys_are_bounded_together() {
    let mut cache = RenderCache::default();
    let mut calls = 0;
    let mut render_large = |_: &KeyView| {
        calls += 1;
        Ok(vec![0; MAX_BYTES / 2 + 1])
    };
    for label in ["one", "two", "one"] {
        let view = KeyView {
            label: label.into(),
            blink_enabled: true,
            ..Default::default()
        };
        cache.render(&view, &mut render_large).unwrap();
    }
    assert_eq!(calls, 3);
    let huge = KeyView {
        sub: "x".repeat(MAX_BYTES),
        blink_enabled: true,
        ..Default::default()
    };
    let before = calls;
    draw(&mut cache, &huge, &mut calls);
    draw(&mut cache, &huge, &mut calls);
    assert_eq!(calls, before + 2);
}

#[test]
fn render_errors_do_not_poison_future_attempts() {
    let mut cache = RenderCache::default();
    let view = KeyView {
        blink_enabled: true,
        ..Default::default()
    };
    assert!(
        cache
            .render(&view, |_| Err(io::Error::other("temporary")))
            .is_err()
    );
    let mut calls = 0;
    draw(&mut cache, &view, &mut calls);
    draw(&mut cache, &view, &mut calls);
    assert_eq!(calls, 1);
}

#[test]
fn changing_clock_and_latency_use_previous_frames_without_retaining_history() {
    let mut cache = RenderCache::default();
    let mut calls = 0;
    let mut old = Vec::new();
    let mut last = Vec::new();
    for time in 0..100 {
        let views: Vec<_> = [format!("12:{time}"), format!("200 · {time} ms")]
            .map(|sub| KeyView {
                sub,
                ..Default::default()
            })
            .into();
        let mut rasterize = |_: &KeyView| {
            calls += 1;
            Ok(vec![42])
        };
        let next = cache.frame(&views, &old, &last, &mut rasterize).unwrap();
        let unchanged = cache.frame(&views, &views, &next, &mut rasterize).unwrap();
        for (next, unchanged) in next.iter().zip(&unchanged) {
            assert!(Arc::ptr_eq(next, unchanged));
        }
        old = views;
        last = next;
    }
    assert_eq!(calls, 200);
    assert!(cache.entries.is_empty());
    assert_eq!(cache.entries.capacity(), 0);
    assert_eq!(cache.bytes, 0);
}

#[test]
fn stopping_the_last_visible_blink_releases_old_images_and_entry_storage() {
    let mut cache = RenderCache::default();
    let mut calls = 0;
    let mut rasterize = |view: &KeyView| {
        calls += 1;
        Ok(vec![u8::from(view.blink)])
    };
    let mut views = vec![
        KeyView {
            blink_enabled: true,
            blink: true,
            ..Default::default()
        },
        KeyView::default(),
    ];
    let bright = cache.frame(&views, &[], &[], &mut rasterize).unwrap();
    let old_phase = Arc::downgrade(&bright[0]);
    let old = views.clone();
    views[0].blink = false;
    let dark = cache.frame(&views, &old, &bright, &mut rasterize).unwrap();
    drop(bright);
    assert!(old_phase.upgrade().is_some());
    let old = views.clone();
    views[0].blink_enabled = false;
    let stopped = cache.frame(&views, &old, &dark, &mut rasterize).unwrap();
    assert!(Arc::ptr_eq(&stopped[1], &dark[1]));
    assert!(old_phase.upgrade().is_none());
    assert!(cache.entries.is_empty());
    assert_eq!(cache.entries.capacity(), 0);
    assert_eq!(cache.bytes, 0);
    assert_eq!(calls, 4);
}
