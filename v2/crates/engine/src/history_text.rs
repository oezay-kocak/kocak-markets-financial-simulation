//! Shared, lossless labels for dense histories. Serialization stays a string.
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Visitor};
use std::{cell::RefCell, collections::HashMap, fmt, ops::Deref, sync::{Arc, Weak}};

thread_local! {
    // Weak entries never keep a world's labels alive after its histories drop.
    static LABELS: RefCell<HashMap<String, Weak<String>>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct HistoryText(Option<Arc<String>>);
impl HistoryText {
    pub fn as_str(&self) -> &str { self.0.as_ref().map_or("", |text| text.as_str()) }
    pub(crate) fn storage_id(&self)->usize {self.0.as_ref().map_or(0,|p|Arc::as_ptr(p)as usize)}
}
impl From<&str> for HistoryText {
    fn from(value: &str) -> Self {
        if value.is_empty() { return Self::default(); }
        LABELS.with(|labels| {
            let mut labels = labels.borrow_mut();
            if let Some(text) = labels.get(value).and_then(Weak::upgrade) { return Self(Some(text)); }
            if labels.len() >= 4096 { labels.retain(|_, text| text.strong_count() > 0); }
            // Arc<String> is a thin pointer: the string length/capacity lives
            // once per shared label, rather than in every history point.
            let text = Arc::new(value.to_owned());
            labels.insert(value.to_owned(), Arc::downgrade(&text));
            Self(Some(text))
        })
    }
}
impl From<String> for HistoryText { fn from(value: String) -> Self { Self::from(value.as_str()) } }
impl Deref for HistoryText { type Target = str; fn deref(&self) -> &str { self.as_str() } }
impl AsRef<str> for HistoryText { fn as_ref(&self) -> &str { self.as_str() } }
impl fmt::Display for HistoryText { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { self.as_str().fmt(f) } }
impl PartialEq<str> for HistoryText { fn eq(&self, other: &str) -> bool { self.as_str() == other } }
impl PartialEq<&str> for HistoryText { fn eq(&self, other: &&str) -> bool { self.as_str() == *other } }
impl PartialEq<String> for HistoryText { fn eq(&self, other: &String) -> bool { self.as_str() == other } }
impl Serialize for HistoryText {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(self.as_str()) }
}
impl<'de> Deserialize<'de> for HistoryText {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Text;
        impl<'de> Visitor<'de> for Text {
            type Value = HistoryText;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("a history label") }
            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Self::Value, E> { Ok(s.into()) }
            fn visit_string<E: serde::de::Error>(self, s: String) -> Result<Self::Value, E> { Ok(s.into()) }
        }
        d.deserialize_str(Text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapped_history_preserves_v1_retention_and_tuple_order() {
        let mut compact = crate::real_state::Series::new();
        for i in 0..1300 {
            crate::real_state::append_at(&mut compact, i as f64 * 0.125, &format!("label-{i}"));
        }
        let original: Vec<_> = (400..1300).map(|i| (i as f64 * 0.125, format!("label-{i}"), String::new())).collect();
        let bytes = serde_json::to_vec(&original).unwrap();
        assert_eq!(serde_json::to_vec(&compact).unwrap(), bytes);
        let restored: crate::real_state::Series = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(compact, restored);
        assert!(compact.capacity() <= 900, "Bounded histories must not keep a doubled allocation");
    }
    #[test]
    fn labels_share_allocations_and_preserve_original_tuple_json() {
        let original = vec![(0.010000000000000002, "29.02.1992", ""), (-0.0, "29.02.1992", "Ω\0note")];
        let bytes = serde_json::to_vec(&original).unwrap();
        let compact: crate::real_state::Series = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&compact).unwrap(), bytes);
        let weak = Arc::downgrade(compact[0].1.0.as_ref().unwrap());
        assert!(Arc::ptr_eq(compact[0].1.0.as_ref().unwrap(), compact[1].1.0.as_ref().unwrap()));
        assert!(compact[0].2.0.is_none());
        assert!(std::mem::size_of::<crate::real_state::Point>() < std::mem::size_of::<(f64, String, String)>());
        drop(compact);
        assert!(weak.upgrade().is_none(), "The pool must not retain dropped histories");
    }
}
