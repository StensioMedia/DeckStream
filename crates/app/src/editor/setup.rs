use crate::service::Service;
use deckstream_adapters::windows::desktop::{self, BrainSetupWindow};
use deckstream_server::HttpReply;
use serde_json::json;
use std::io;

impl Service {
    pub(super) async fn setup_windows(&self, op: &str) -> HttpReply {
        let result = if self.virtual_mode {
            Err("Installationen kräver den vanliga Windows-instansen.".to_owned())
        } else if op == "setup_autostart" {
            self.setup_autostart().await
        } else {
            self.setup_brain_ssh().await
        };
        self.audit.record(
            None,
            op,
            match &result {
                Ok(s) => s,
                Err(e) => e,
            },
        );
        result.map(|message| json!({"message":message}))
    }

    async fn setup_autostart(&self) -> Result<&'static str, String> {
        let guard = self
            .disk
            .clone()
            .try_lock_owned()
            .map_err(|_| "En inställning sparas redan. Försök igen om en stund.".to_owned())?;
        let root = self.files.root.clone();
        tokio::task::spawn_blocking(move || -> io::Result<()> {
            let _guard = guard;
            let root = std::path::absolute(root)?;
            desktop::install_with_data_dir(&std::env::current_exe()?, Some(&root))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        Ok("Autostart är installerad för ditt Windows-konto med den aktuella datakatalogen.")
    }

    async fn setup_brain_ssh(&self) -> Result<&'static str, String> {
        let guard = self
            .brain_setup
            .clone()
            .try_lock_owned()
            .map_err(|_| "Fönstret för SSH-inställning är redan öppet.".to_owned())?;
        let root = self.files.root.clone();
        let audit = self.audit.clone();
        tokio::task::spawn_blocking(move || -> io::Result<()> {
            let window = BrainSetupWindow::open(&std::path::absolute(root)?)?;
            tokio::task::spawn_blocking(move || {
                let _guard = guard;
                let message = match window.wait() {
                    Ok(true) => "SSH för den konfigurerade servern verifierades.".to_owned(),
                    Ok(false) => "SSH-provet misslyckades eller avbröts.".to_owned(),
                    Err(e) => format!("Kunde inte läsa fönstrets resultat: {e}"),
                };
                audit.record(None, "setup_brain_ssh", &message);
            });
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        Ok(
            "SSH-fönstret har öppnats för servern brain i dina sparade inställningar. Följ anvisningarna där och läs resultatet innan du stänger det.",
        )
    }
}
