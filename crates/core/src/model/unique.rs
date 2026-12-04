use serde::de::{Deserialize, Deserializer, Error, MapAccess, Visitor};
use std::{collections::BTreeMap, fmt, marker::PhantomData};

pub(super) fn unique_map<'de, D, K, V>(input: D) -> Result<BTreeMap<K, V>, D::Error>
where
    D: Deserializer<'de>,
    K: Ord + Deserialize<'de> + fmt::Display,
    V: Deserialize<'de>,
{
    input.deserialize_map(Unique(PhantomData))
}

struct Unique<K, V>(PhantomData<(K, V)>);

impl<'de, K, V> Visitor<'de> for Unique<K, V>
where
    K: Ord + Deserialize<'de> + fmt::Display,
    V: Deserialize<'de>,
{
    type Value = BTreeMap<K, V>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ett objekt med unika nycklar")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
        let mut items = BTreeMap::new();
        while let Some(key) = input.next_key::<K>()? {
            if items.contains_key(&key) {
                return Err(A::Error::custom(format!(
                    "Nyckeln ”{key}” förekommer flera gånger."
                )));
            }
            items.insert(key, input.next_value()?);
        }
        Ok(items)
    }
}
