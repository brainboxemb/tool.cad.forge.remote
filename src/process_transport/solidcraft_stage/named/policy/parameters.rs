//! Admission-only scalar checks; original expressions are forwarded unchanged.
//! This is not a CAD expression engine. Only the reviewed arithmetic subset
//! needed for a literal mm parameter and its associative anchor is admitted.
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

const MAX_PARAMS:usize=8;
const MAX_DIM:f64=1000.;
const MAX_COORD:f64=10000.;
const MAX_EXPR_BYTES:usize=128;
const MAX_DEPTH:usize=16;

#[derive(Default)]
pub(super) struct Parameters{
    values:BTreeMap<String,f64>,
    referenced:BTreeSet<String>,
}

impl Parameters{
    pub(super) fn declaration(&self,params:&serde_json::Map<String,Value>)->Option<(String,f64)>{
        if params.len()!=3||params.get("unit")?.as_str()? != "mm"||self.values.len()>=MAX_PARAMS{return None;}
        let name=params.get("name")?.as_str()?;
        // Limit this first reviewed capability to the catalog's mm convention.
        if !identifier(name)||!name.ends_with("_mm")||self.values.contains_key(name){return None;}
        let value=length(params.get("expression")?.as_f64()?)?;
        Some((name.to_owned(),value))
    }

    pub(super) fn confirm(&mut self,name:String,value:f64,reply:&Value)->Option<()>{
        if self.values.len()>=MAX_PARAMS||self.values.contains_key(&name)||reply.as_object()?.len()!=4
            ||reply["name"]!=name||reply["unit"]!="mm"||reply["value"].as_f64()!=Some(value)
            ||reply["display_value"].as_f64()!=Some(value){return None;}
        self.values.insert(name,value);
        Some(())
    }

    pub(super) fn length_ref(&self,v:&Value,refs:&mut BTreeSet<String>)->Option<()>{
        if let Some(n)=v.as_f64(){length(n)?;return Some(());}
        let name=v.as_str()?;
        length(*self.values.get(name)?)?;
        refs.insert(name.to_owned());
        Some(())
    }

    /// A reviewed dimensional expression, forwarded unchanged to SolidCraft.
    pub(super) fn length_expr(&self,v:&Value,refs:&mut BTreeSet<String>)->Option<()>{
        if let Some(n)=v.as_f64(){length(n)?;return Some(());}
        let (n,used)=expression(v.as_str()?,&self.values)?;
        length(n)?;
        refs.extend(used);
        Some(())
    }

    pub(super) fn point_expr(&self,v:&Value,refs:&mut BTreeSet<String>)->Option<()>{
        let rows=v.as_array()?;
        if rows.len()!=3{return None;}
        for row in rows{
            if let Some(n)=row.as_f64(){bounded(n)?;continue;}
            let (n,used)=expression(row.as_str()?,&self.values)?;
            bounded(n)?;
            refs.extend(used);
        }
        Some(())
    }

    pub(super) fn record_references(&mut self,refs:BTreeSet<String>){self.referenced.extend(refs);}
    pub(super) fn empty(&self)->bool{self.values.is_empty()}

    /// Compare only actual, typed user rows, with literal expressions and
    /// reported native feature dependencies. Do not retain arbitrary payloads.
    pub(super) fn snapshot(&self,table:&Value)->Option<Value>{
        let mut rows=BTreeMap::new();
        for row in table["parameters"].as_array()?{
            if row["source"]!="user"{continue;}
            let name=row["name"].as_str()?;
            let n=*self.values.get(name)?;
            if row["unit"]!="mm"||row.get("error")? != &Value::Null
                ||row["value"].as_f64()!=Some(n)||row["display_value"].as_f64()!=Some(n)
                ||row["expression"].as_str()?.parse::<f64>().ok()!=Some(n)
                ||!row["uses"].as_array()?.is_empty(){return None;}
            let used=row["used_by"].as_array()?;
            if self.referenced.contains(name)&&used.is_empty(){return None;}
            let mut ids=BTreeSet::new();
            for id in used{
                let id=id.as_str()?;
                if !identifier(id)||!ids.insert(id.to_owned()){return None;}
            }
            if rows.insert(name.to_owned(),json!({"name":name,"value":n,"unit":"mm",
                "expression":row["expression"],"used_by":ids})).is_some(){return None;}
        }
        if rows.len()!=self.values.len(){return None;}
        Some(json!(rows))
    }
}

fn identifier(s:&str)->bool{
    !s.is_empty()&&s.len()<=64&&s.as_bytes()[0].is_ascii_alphabetic()
        &&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')
}
fn length(n:f64)->Option<f64>{(n.is_finite()&&n>0.&&n<=MAX_DIM).then_some(n)}
fn bounded(n:f64)->Option<f64>{(n.is_finite()&&n.abs()<=MAX_COORD).then_some(n)}

fn expression(s:&str,values:&BTreeMap<String,f64>)->Option<(f64,BTreeSet<String>)>{
    if s.is_empty()||s.len()>MAX_EXPR_BYTES||!s.is_ascii(){return None;}
    let mut p=Parser{s:s.as_bytes(),i:0,values,used:BTreeSet::new()};
    let n=p.sum(0)?;
    p.space();
    if p.i!=p.s.len()||p.used.is_empty()||!n.length{return None;}
    Some((n.value,p.used))
}
// Dimensional checks are only for admission, not CAD evaluation. The original
// source expression, not this checked magnitude, is sent to the backend.
#[derive(Clone,Copy)]
struct Scalar{value:f64,length:bool}
impl Scalar{
    fn new(value:f64,length:bool)->Option<Self>{Some(Self{value:bounded(value)?,length})}
    fn sum(self,rhs:Self,subtract:bool)->Option<Self>{
        if self.length!=rhs.length{return None;}
        Self::new(if subtract{self.value-rhs.value}else{self.value+rhs.value},self.length)
    }
    fn product(self,rhs:Self,divide:bool)->Option<Self>{
        if divide{
            if rhs.length||rhs.value==0.{return None;}
            Self::new(self.value/rhs.value,self.length)
        }else{
            if self.length&&rhs.length{return None;}
            Self::new(self.value*rhs.value,self.length||rhs.length)
        }
    }
}

struct Parser<'a>{s:&'a [u8],i:usize,values:&'a BTreeMap<String,f64>,used:BTreeSet<String>}
impl Parser<'_>{
    fn space(&mut self){while self.s.get(self.i)==Some(&b' '){self.i+=1;}}
    fn eat(&mut self,b:u8)->bool{self.space();if self.s.get(self.i)==Some(&b){self.i+=1;true}else{false}}
    fn sum(&mut self,d:usize)->Option<Scalar>{
        let mut n=self.product(d)?;
        loop{
            if self.eat(b'+'){n=n.sum(self.product(d)?,false)?;}
            else if self.eat(b'-'){n=n.sum(self.product(d)?,true)?;}
            else{return Some(n);}
        }
    }
    fn product(&mut self,d:usize)->Option<Scalar>{
        let mut n=self.atom(d)?;
        loop{
            if self.eat(b'*'){n=n.product(self.atom(d)?,false)?;}
            else if self.eat(b'/'){n=n.product(self.atom(d)?,true)?;}
            else{return Some(n);}
        }
    }
    fn atom(&mut self,d:usize)->Option<Scalar>{
        if d>=MAX_DEPTH{return None;}
        if self.eat(b'-'){let n=self.atom(d+1)?;return Scalar::new(-n.value,n.length);}
        if self.eat(b'+'){return self.atom(d+1);}
        if self.eat(b'('){let n=self.sum(d+1)?;return self.eat(b')').then_some(n);}
        self.space();
        let start=self.i;
        let first=*self.s.get(self.i)?;
        if first.is_ascii_alphabetic(){
            self.i+=1;
            while self.s.get(self.i).is_some_and(|b|b.is_ascii_alphanumeric()||*b==b'_'){self.i+=1;}
            let name=std::str::from_utf8(&self.s[start..self.i]).ok()?;
            let n=*self.values.get(name)?;
            self.used.insert(name.to_owned());
            return Scalar::new(n,true);
        }
        // Decimal, optionally followed by the exact separated mm token.
        // No exponent, implicit multiplication, other unit or function.
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
        if self.i==start{return None;}
        if self.s.get(self.i)==Some(&b'.'){
            self.i+=1;let fraction=self.i;
            while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
            if self.i==fraction{return None;}
        }
        let value=std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()?;
        let end=self.i;
        self.space();
        let length=self.i>end&&self.s[self.i..].starts_with(b"mm");
        if length{
            self.i+=2;
            if self.s.get(self.i).is_some_and(|b|b.is_ascii_alphanumeric()||*b==b'_'){return None;}
        }
        Scalar::new(value,length)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exact_bottom_anchor_and_bounded_arithmetic(){
        let values=BTreeMap::from([("height_mm".into(),10.)]);
        let (n,used)=expression("(-(-(height_mm * 0.5)))",&values).unwrap();
        assert_eq!(n,5.);
        assert_eq!(used,BTreeSet::from(["height_mm".into()]));
        for bad in ["height_mm / 0","height_mm ** 2","height_mm * 10000","height_mm; 1",
            "abs(height_mm)","height_mm + unknown_mm","height_mm 2","height_mm + 1e3",
            "height_mm + 1mm","height_mm + (2","height_mm + 2)","height_mm + .5",
            "height_mm\n+ 1","height_mm + NaN","height_mm + 2."]{
            assert!(expression(bad,&values).is_none(),"{bad}");
        }
        assert!(expression(&format!("{}height_mm{}","(".repeat(20),")".repeat(20)),&values).is_none());
        assert!(expression(&format!("height_mm{}"," ".repeat(128)),&values).is_none());
    }
    #[test]
    fn dimensional_catalog_expressions_admit_only_bounded_lengths(){
        let values=BTreeMap::from([("size_mm".into(),50.)]);
        for (expr,expected) in [("(size_mm / 1.5)",50./1.5),("((size_mm / 3) * 2)",100./3.),
            ("(0 mm - (size_mm) * 0.5)",-25.),("size_mm + 2 mm",52.)]{
            let (n,refs)=expression(expr,&values).unwrap();
            assert!((n-expected).abs()<1e-8);
            assert_eq!(refs,BTreeSet::from(["size_mm".into()]));
        }
        for bad in ["size_mm + 2","size_mm * size_mm","size_mm / size_mm","1 / size_mm",
            "size_mm / 0.00001","size_mm + 1 cm","size_mm + 1 mmx","size_mm / -0",
            "size_mm // 2","size_mm + 1 mm 2"]{
            assert!(expression(bad,&values).is_none(),"{bad}");
        }
    }

    #[test]
    fn declaration_scope_is_literal_positive_mm_only(){
        let p=Parameters::default();
        for bad in [
            json!({"name":"height_mm","unit":"deg","expression":10}),
            json!({"name":"height_mm","unit":"mm","expression":"10"}),
            json!({"name":"height_mm","unit":"mm","expression":0}),
            json!({"name":"height_mm","unit":"mm","expression":1001}),
            json!({"name":"height","unit":"mm","expression":10}),
            json!({"name":"1height_mm","unit":"mm","expression":10}),
            json!({"name":"height_mm","unit":"mm","expression":10,"comment":"extra"}),
        ]{
            assert!(p.declaration(bad.as_object().unwrap()).is_none(),"{bad}");
        }
    }
    #[test]
    fn only_confirmed_lengths_and_actual_rows(){
        let mut p=Parameters::default();
        let args=json!({"name":"height_mm","expression":10.,"unit":"mm"});
        let (name,n)=p.declaration(args.as_object().unwrap()).unwrap();
        assert!(p.length_ref(&json!("height_mm"),&mut BTreeSet::new()).is_none());
        assert!(p.confirm(name.clone(),n,&json!({"name":name,"unit":"mm","value":11.,"display_value":10.})).is_none());
        p.confirm(name.clone(),n,&json!({"name":name,"unit":"mm","value":10.,"display_value":10.})).unwrap();
        assert!(p.declaration(args.as_object().unwrap()).is_none());
        let mut refs=BTreeSet::new();
        p.length_ref(&json!("height_mm"),&mut refs).unwrap();
        p.point_expr(&json!([0,0,"(-(-(height_mm * 0.5)))"]),&mut refs).unwrap();
        p.record_references(refs);
        let mut table=json!({"parameters":[{"source":"user","name":"height_mm","unit":"mm","value":10.,
            "display_value":10.,"error":null,"expression":"10","uses":[],"used_by":["d3"]}]});
        assert!(p.snapshot(&table).is_some());
        table["parameters"][0]["used_by"]=json!([]);
        assert!(p.snapshot(&table).is_none());
    }
}
