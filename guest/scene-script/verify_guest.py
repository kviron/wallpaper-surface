"""Static import/export/type/limit witness; no guest execution."""
from pathlib import Path
import sys, hashlib, json
raw=Path(sys.argv[1]).read_bytes()
assert raw[:8]==b'\0asm\1\0\0\0'
def leb(a,p):
 n=s=0
 while True:
  x=a[p];p+=1;n|=(x&127)<<s;s+=7
  if x<128:return n,p
  assert s<=35
p=8; sec={}
while p<len(raw):
 i=raw[p];p+=1;n,p=leb(raw,p);end=p+n
 assert end<=len(raw)
 if i:
  assert i not in sec
  sec[i]=raw[p:end]
 p=end
assert 8 not in sec, 'no start allowed'
assert sec.get(2,b'\0')==b'\0', 'no imports allowed'
names={0x7f:'i32',0x7e:'i64',0x7d:'f32',0x7c:'f64',0x70:'funcref',0x6f:'externref'}
T=sec[1]; n,p=leb(T,0); types=[]
for _ in range(n):
 assert T[p]==0x60;p+=1;k,p=leb(T,p);params=[names[x] for x in T[p:p+k]];p+=k;k,p=leb(T,p);results=[names[x] for x in T[p:p+k]];p+=k;types.append([params,results])
assert p==len(T)
F=sec[3];n,p=leb(F,0);funcs=[]
for _ in range(n):
 v,p=leb(F,p);funcs.append(v)
assert p==len(F)
E=sec[7];n,p=leb(E,0);exports={}
for _ in range(n):
 l,p=leb(E,p);name=E[p:p+l].decode();p+=l;kind=E[p];p+=1;index,p=leb(E,p);assert name not in exports
 if kind==0:exports[name]=types[funcs[index]]
 elif kind==2:exports[name]=['memory', index]
 else:raise ValueError('unexpected export')
assert p==len(E)
expected={
 'memory':['memory',0], '_initialize':[[],[]],
 'ws_time':[['i64','i64','i32'],['i32']],
 'ws_init':[['i32','i32','i64','i64','i64','i32','i32','i32','i32','i32'],['i32']],
 'ws_frame':[['f64','f64','f64'],['i32']],
 'ws_timer_ptr':[[],['i32']], 'ws_timer_count':[[],['i32']],
 'ws_input':[['i32'],['i32']], 'ws_load':[[],['i32']],
 'ws_call':[['i32'],['i32']], 'ws_output_ptr':[[],['i32']],
 'ws_output_len':[[],['i32']]
}
assert exports==expected
M=sec[5];count,p=leb(M,0);flags,p=leb(M,p);mn,p=leb(M,p);mx,p=leb(M,p)
assert (count,flags,p)==(1,1,len(M)) and (mn,mx)==(18,16384)
A=sec[4];count,p=leb(A,0);assert A[p]==0x70;p+=1;flags,p=leb(A,p);tm,p=leb(A,p);tx,p=leb(A,p)
assert (count,flags,p)==(1,1,len(A)) and (tm,tx)==(512,512)
print(json.dumps({'sha256':hashlib.sha256(raw).hexdigest(),'bytes':len(raw),'imports':[],'has_start':False,'exports':exports,'memory_pages':{'min':mn,'max':mx},'table_elements':{'min':tm,'max':tx}},indent=2))
