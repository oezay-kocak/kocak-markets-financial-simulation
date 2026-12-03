//! Lossless sharing of identical physical-display histories. All original
//! tuples and retention windows remain available to existing readers.
use crate::{history_text::HistoryText, real_state::Point};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{cell::RefCell, collections::{HashMap,VecDeque}, ops::{Deref,DerefMut}, sync::{Arc,Weak,OnceLock}};

const MEMO_LIMIT:usize=8192;
type Points=VecDeque<Point>;
use crate::packed_series::Storage;
#[derive(Clone,Debug)]
pub struct Series(Arc<Storage>);
#[derive(Eq,PartialEq,Hash)]
struct Step {source:usize,value:u64,label:usize,replace:bool}
struct Transition {
    // Keep the source's control block, not its history, alive. Its address
    // cannot be reused while this memo key exists. Arc::make_mut also detaches
    // weak pointers before any in-place write, including arbitrary DerefMut.
    _source:Weak<Storage>,
    target:Weak<Storage>,
}
type SmallKey=Vec<(u64,String,String)>;
thread_local!{
    static STEPS:RefCell<HashMap<Step,Transition>>=RefCell::new(HashMap::new());
    static SMALL:RefCell<HashMap<SmallKey,Weak<Storage>>>=RefCell::new(HashMap::new());
}
impl Default for Series {
    fn default()->Self {
        static EMPTY:OnceLock<Arc<Storage>>=OnceLock::new();
        Self(EMPTY.get_or_init(||Arc::new(Storage::empty())).clone())
    }
}
impl Series {
    pub fn new()->Self{Self::default()}
    pub fn len(&self)->usize{self.0.len()}
    pub fn is_empty(&self)->bool{self.0.len()==0}
    pub fn capacity(&self)->usize{self.0.capacity()}
    pub fn back(&self)->Option<&Point>{self.0.back()}
    #[doc(hidden)] pub fn memory_stats(&self)->(usize,usize){(Arc::as_ptr(&self.0)as usize,self.0.bytes())}
    pub(crate) fn serialize_tail<S:Serializer>(&self,s:S,limit:usize)->Result<S::Ok,S::Error>{self.0.serialize_tail(s,limit)}
    pub(crate) fn append(&mut self,value:f64,label:&HistoryText,replace:bool){
        // Unique histories retain the ordinary in-place update path. Shared
        // histories reuse a transition only from the exact immutable source.
        let owners=Arc::strong_count(&self.0);
        if owners==1 && Arc::weak_count(&self.0)==0 {write(Arc::make_mut(&mut self.0),value,label,replace);return;}
        // A live target contains this exact label allocation. If the target
        // dies, a reused label address cannot hit: the target weak upgrade fails.
        let key=Step {source:Arc::as_ptr(&self.0)as usize,value:value.to_bits(),label:label.storage_id(),replace};
        STEPS.with(|memo|{
            let mut memo=memo.borrow_mut();
            if let Some(target)=memo.get(&key).and_then(|v|v.target.upgrade()) {self.0=target;return;}
            // Two owners commonly mean only public world + private candidate,
            // not repeated rows. Avoid filling the memo with unique histories.
            // Existing hits must still be checked for the final source owner.
            if owners<=2 && !self.0.is_empty(){write(Arc::make_mut(&mut self.0),value,label,replace);return;}
            if memo.len()>=MEMO_LIMIT{
                memo.retain(|_,v|v._source.strong_count()>0 && v.target.strong_count()>0);
                if memo.len()>=MEMO_LIMIT{memo.clear();}
            }
            let source=Arc::downgrade(&self.0);
            write(Arc::make_mut(&mut self.0),value,label,replace);
            memo.insert(key,Transition{_source:source,target:Arc::downgrade(&self.0)});
        });
    }
}
fn write(series:&mut Storage,value:f64,label:&HistoryText,replace:bool){series.append(value,label,replace);}

impl From<Points> for Series {
    fn from(points:Points)->Self {
        if points.is_empty(){return Self::new();}
        // Checkpoint display tails contain at most two tuples. Sharing exact
        // tails makes cold starts participate too, without hashing long series.
        if points.len()<=2 {
            // Keys own plain text, never the HistoryText pool's Arc owners.
            let key:SmallKey=points.iter().map(|p|(p.0.to_bits(),p.1.to_string(),p.2.to_string())).collect();
            return SMALL.with(|memo|{
                let mut memo=memo.borrow_mut();
                if let Some(target)=memo.get(&key).and_then(Weak::upgrade){return Self(target);}
                if memo.len()>=MEMO_LIMIT{memo.clear();}
                let result=Self(Arc::new(Storage::from_points(points)));memo.insert(key,Arc::downgrade(&result.0));result
            });
        }
        Self(Arc::new(Storage::from_points(points)))
    }
}
impl From<Vec<Point>> for Series {fn from(points:Vec<Point>)->Self{Points::from(points).into()}}
impl FromIterator<Point> for Series {fn from_iter<I:IntoIterator<Item=Point>>(i:I)->Self{i.into_iter().collect::<Points>().into()}}
impl Deref for Series {type Target=Points;fn deref(&self)->&Points{&self.0}}
impl DerefMut for Series {fn deref_mut(&mut self)->&mut Points{Arc::make_mut(&mut self.0).deref_mut()}}
impl PartialEq for Series {fn eq(&self,other:&Self)->bool{self.0==other.0}}
impl Serialize for Series {fn serialize<S:Serializer>(&self,s:S)->Result<S::Ok,S::Error>{self.0.as_ref().serialize(s)}}
impl<'de> Deserialize<'de> for Series {fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error>{Points::deserialize(d).map(Into::into)}}
impl<'a> IntoIterator for &'a Series {type Item=&'a Point;type IntoIter=std::collections::vec_deque::Iter<'a,Point>;fn into_iter(self)->Self::IntoIter{self.iter()}}
impl<'a> IntoIterator for &'a mut Series {type Item=&'a mut Point;type IntoIter=std::collections::vec_deque::IterMut<'a,Point>;fn into_iter(self)->Self::IntoIter{self.iter_mut()}}
impl IntoIterator for Series {type Item=Point;type IntoIter=std::collections::vec_deque::IntoIter<Point>;fn into_iter(self)->Self::IntoIter{Arc::try_unwrap(self.0).unwrap_or_else(|p|(*p).clone()).into_points().into_iter()}}
