//! Keep existing history tails without allocating a transient extra point.
pub(crate) fn push<T>(history: &mut Vec<T>, point: T, limit: usize) {
    if limit == 0 { history.clear(); return; }
    if history.len() >= limit { history.drain(..history.len() - limit + 1); }
    if history.capacity() > limit { history.shrink_to(limit); }
    if history.len() == history.capacity() {
        let target = history.capacity().saturating_mul(2).max(4).min(limit);
        history.reserve_exact(target - history.len());
    }
    history.push(point);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_tails_and_tuple_json_survive_repeated_boundaries() {
        for limit in [0,1,2,260,520,1040,2000] {
            let mut original=vec![];let mut bounded=vec![];
            for i in 0..4100 {
                let point=(if i%2==0{-0.0}else{i as f64+0.125},format!("Ω\0date-{i}"),String::new());
                original.push(point.clone());if original.len()>limit{original.drain(..original.len()-limit);}
                push(&mut bounded,point,limit);
                assert_eq!(original,bounded);
                if limit>0 {assert!(bounded.capacity()<=limit);}
            }
            assert_eq!(serde_json::to_vec(&original).unwrap(),serde_json::to_vec(&bounded).unwrap());
        }
    }
    #[test]
    fn oversized_loaded_capacity_keeps_all_required_tail_values() {
        let mut history=Vec::with_capacity(10000);
        history.extend((0..900).map(|i|(i as f64,format!("day-{i}"))));
        let mut original=history.clone();let next=(901.,"next".into());
        original.push(next.clone());original.drain(..original.len()-520);
        push(&mut history,next,520);
        assert_eq!(history,original);assert!(history.capacity()<=520);
        assert_eq!(serde_json::to_vec(&history).unwrap(),serde_json::to_vec(&original).unwrap());
    }
}
