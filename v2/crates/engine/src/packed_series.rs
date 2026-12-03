//! In-memory encoding only. Tuple JSON and floating-point bits stay unchanged.
use crate::{history_text::HistoryText,real_state::Point};
use chrono::{Datelike,NaiveDate};
use serde::{Serialize,Serializer};
use std::{cell::RefCell,collections::VecDeque,ops::{Deref,DerefMut},sync::OnceLock};
type Points=VecDeque<Point>;
#[derive(Clone,Copy,Debug,Eq,PartialEq)]enum Style{Dotted,Iso}
thread_local!{static DATE:RefCell<Option<(String,Option<(Style,i32)>)>>=const{RefCell::new(None)};}
fn parse(s:&str)->Option<(Style,i32)>{DATE.with(|cache|{let mut c=cache.borrow_mut();if let Some((label,result))=&*c{if label==s{return *result;}}
 let result=[(Style::Dotted,"%d.%m.%Y"),(Style::Iso,"%Y-%m-%d")].into_iter().find_map(|(style,format)|{
  let d=NaiveDate::parse_from_str(s,format).ok()?;(d.format(format).to_string()==s).then_some((style,d.num_days_from_ce()))});*c=Some((s.to_owned(),result));result})}
fn label(style:Style,day:i32)->HistoryText{NaiveDate::from_num_days_from_ce_opt(day).unwrap().format(match style{Style::Dotted=>"%d.%m.%Y",Style::Iso=>"%Y-%m-%d"}).to_string().into()}
#[derive(Clone,Debug)]enum Dates{Linear{first:i32,step:i32},Explicit(VecDeque<i32>)}
impl Dates{
 fn at(&self,i:usize)->i32{match self{Self::Linear{first,step}=>(*first as i64+*step as i64*i as i64)as i32,Self::Explicit(v)=>v[i]}}
 fn push(&mut self,day:i32,len:usize){match self{
  Self::Linear{first,step}=>{if len==0{*first=day;*step=0;}else if len==1{*step=day-*first;}else if *first as i64+*step as i64*len as i64!=day as i64{let mut v:VecDeque<_>=(0..len).map(|i|(*first as i64+*step as i64*i as i64)as i32).collect();v.push_back(day);*self=Self::Explicit(v);}},
  Self::Explicit(v)=>v.push_back(day)}}
 fn pop_front(&mut self){match self{Self::Linear{first,step}=>*first=(*first as i64+*step as i64)as i32,Self::Explicit(v)=>{v.pop_front();}}}
 fn pop_back(&mut self){if let Self::Explicit(v)=self{v.pop_back();}}
 fn bytes(&self)->usize{match self{Self::Linear{..}=>0,Self::Explicit(v)=>v.capacity()*4}}
}
#[derive(Clone,Debug)]struct Packed{values:VecDeque<f64>,dates:Dates,style:Style,last:Option<Point>}
impl Packed{
 fn empty()->Self{Self{values:VecDeque::new(),dates:Dates::Linear{first:0,step:0},style:Style::Dotted,last:None}}
 fn point(&self,i:usize)->Point{if i+1==self.values.len(){return self.last.as_ref().unwrap().clone();}(self.values[i],label(self.style,self.dates.at(i)),Default::default())}
 fn append(&mut self,value:f64,text:&HistoryText,day:i32,replace:bool){
  if replace{while !self.values.is_empty()&&self.dates.at(self.values.len()-1)==day{self.values.pop_back();self.dates.pop_back();}}
  while self.values.len()>=900{self.values.pop_front();self.dates.pop_front();}
  if self.values.capacity()>900{self.values.shrink_to(900);}
  if self.values.len()==self.values.capacity(){let target=self.values.capacity().saturating_mul(2).max(4).min(900);self.values.reserve_exact(target-self.values.len());}
  if let Dates::Explicit(v)=&mut self.dates{if v.capacity()>900{v.shrink_to(900);}if v.len()==v.capacity(){let target=v.capacity().saturating_mul(2).max(4).min(900);v.reserve_exact(target-v.len());}}
  self.dates.push(day,self.values.len());self.values.push_back(value);self.last=Some((value,text.clone(),Default::default()));
 }
}
#[derive(Clone,Debug)]enum Data{Raw(Points),Packed(Packed)}
#[derive(Debug)]pub(crate) struct Storage{data:Data,expanded:OnceLock<Points>}
impl Clone for Storage{fn clone(&self)->Self{Self{data:self.data.clone(),expanded:OnceLock::new()}}}
impl Storage{
 pub fn empty()->Self{Self{data:Data::Packed(Packed::empty()),expanded:OnceLock::new()}}
 pub fn from_points(points:Points)->Self{
  let mut packed=Packed::empty();let mut valid=true;
  packed.values.reserve_exact(points.len());
  for p in &points{let Some((style,day))=parse(p.1.as_str())else{valid=false;break;};if !p.2.is_empty()||(!packed.values.is_empty()&&style!=packed.style){valid=false;break;}
   packed.style=style;packed.dates.push(day,packed.values.len());packed.values.push_back(p.0);packed.last=Some(p.clone());}
  Self{data:if valid{Data::Packed(packed)}else{Data::Raw(points)},expanded:OnceLock::new()}
 }
 pub fn len(&self)->usize{match &self.data{Data::Raw(v)=>v.len(),Data::Packed(p)=>p.values.len()}}
 pub fn is_empty(&self)->bool{self.len()==0}
 pub fn capacity(&self)->usize{match &self.data{Data::Raw(v)=>v.capacity(),Data::Packed(p)=>p.values.capacity()}}
 pub fn back(&self)->Option<&Point>{match &self.data{Data::Raw(v)=>v.back(),Data::Packed(p)=>p.last.as_ref()}}
 fn point(&self,i:usize)->Point{match &self.data{Data::Raw(v)=>v[i].clone(),Data::Packed(p)=>p.point(i)}}
 pub fn bytes(&self)->usize{(match &self.data{Data::Raw(v)=>v.capacity()*std::mem::size_of::<Point>(),Data::Packed(p)=>p.values.capacity()*8+p.dates.bytes()})+self.expanded.get().map_or(0,|v|v.capacity()*std::mem::size_of::<Point>())}
 pub fn to_points(&self)->Points{(0..self.len()).map(|i|self.point(i)).collect()}
 pub fn into_points(self)->Points{match self.data{Data::Raw(v)=>v,Data::Packed(p)=>self.expanded.into_inner().unwrap_or_else(||(0..p.values.len()).map(|i|p.point(i)).collect())}}
 pub fn append(&mut self,value:f64,text:&HistoryText,replace:bool){
  self.expanded.take();
  if let Data::Packed(p)=&mut self.data {if let Some((style,day))=parse(text.as_str()){if p.values.is_empty()||style==p.style{p.style=style;p.append(value,text,day,replace);return;}}}
  let points=self.deref_mut();if replace{while points.back().is_some_and(|p|p.1==*text){points.pop_back();}}
  if points.len()>=900{points.drain(..points.len()-899);}if points.capacity()>900{points.shrink_to(900);}if points.len()==points.capacity(){let target=points.capacity().saturating_mul(2).max(4).min(900);points.reserve_exact(target-points.len());}points.push_back((value,text.clone(),Default::default()));
 }
 pub fn serialize_tail<S:Serializer>(&self,s:S,limit:usize)->Result<S::Ok,S::Error>{s.collect_seq((self.len().saturating_sub(limit)..self.len()).map(|i|self.point(i)))}
}
impl Deref for Storage{type Target=Points;fn deref(&self)->&Points{match &self.data{Data::Raw(v)=>v,Data::Packed(_)=>self.expanded.get_or_init(||self.to_points())}}}
impl DerefMut for Storage{fn deref_mut(&mut self)->&mut Points{if matches!(&self.data,Data::Packed(_)){let points=self.expanded.take().unwrap_or_else(||self.to_points());self.data=Data::Raw(points);}match &mut self.data{Data::Raw(v)=>v,_=>unreachable!()}}}
impl PartialEq for Storage{fn eq(&self,b:&Self)->bool{self.len()==b.len()&&(0..self.len()).all(|i|self.point(i)==b.point(i))}}
impl Serialize for Storage{fn serialize<S:Serializer>(&self,s:S)->Result<S::Ok,S::Error>{self.serialize_tail(s,usize::MAX)}}
