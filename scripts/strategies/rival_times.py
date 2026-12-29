#!/usr/bin/env python3
"""How long laicai, vectorbt and bt take over rule 08 on Sundays, and laicai and vectorbt over 200 accounts that drew lots.

    rival_times.py DATA LAICAI WORKDIR OUT        after weekdays.py; prints

laicai is a whole process that reads its tape as text, with funding. The others
start from arrays in memory and have none. Writing tapes and building arrays is
not counted. vectorbt runs with both of its engines; pip install vectorbt[rust].
"""
import random, statistics as st, subprocess, sys, time; from concurrent.futures import ThreadPoolExecutor
import numpy as np, pandas as pd, vectorbt as vbt, others as R, winner as w
w.begin(sys.argv); EXE, WORK = sys.argv[2:4]; days=w.DAYS[6]; i=pd.to_datetime([str(z[0]) for z in days]); names=sorted({j for *_,x in days if x for j in x})
C=pd.DataFrame([[int(p[j].split(',')[4])/1e9 if j in p else np.nan for j in names] for _,p,_ in days],i,names); mat=lambda W: pd.DataFrame([[np.nan]*len(names) if x is None else [x.get(j,0)/1e6 for j in names] for x in W],i,names); W=mat([z[2] for z in days])
w.write(f'{WORK}/slim.tape',days,[z[2] for z in days])
def exe(p):
    t=time.perf_counter(); subprocess.run([EXE,'replay','--tape',p,'--purse','10000','--json'],stdout=subprocess.DEVNULL,check=True); return time.perf_counter()-t
def vr(W,C,eng='rust'):
    t=time.perf_counter(); P=C.ffill(); w_=W.where(P.notna()); vbt.Portfolio.from_orders(P,size=w_,size_type='targetpercent',fees=.001,init_cash=1e4,cash_sharing=True,group_by=True,call_seq='auto',freq='1D',engine=eng).value(); return time.perf_counter()-t
T={'laicai, every coin':[], 'laicai, coins held':[], 'vectorbt':[], 'vectorbt, rust':[], 'bt':[]}
for r in range(12):
    T['laicai, every coin'].append(exe(w.BASE[6])); T['laicai, coins held'].append(exe(f'{WORK}/slim.tape')); T['vectorbt'].append(vr(W,C,'numba')); T['vectorbt, rust'].append(vr(W,C)); T['bt'].append(R.bt_(W,C)[0])
print({k:(round(st.median(v[1:]),4),round(min(v[1:]),4),round(max(v[1:]),4)) for k,v in T.items()},flush=True)
# many at once: accounts that drew lots
r=random.Random(5); lots=[]
for _ in range(200):
    L=[]
    for _,p,x in days:
        if x is None: L.append(None); continue
        pool=[j for j in names if j in p]; c=r.sample(pool,20); L.append({j:(100000 if k<10 else -100000) for k,j in enumerate(c)})
    lots.append(L)
paths=[]
for k,L in enumerate(lots): paths.append(f'{WORK}/s{k}.tape'); w.write(paths[-1],days,L)
def many(n):
    t=time.perf_counter()
    with ThreadPoolExecutor(n) as p: list(p.map(exe,paths))
    return time.perf_counter()-t
P=C.ffill()
def vb(eng,k=50):
    t=0
    for a in range(0,200,k):
        w_=pd.concat([mat(L) for L in lots[a:a+k]],axis=1,keys=range(k)); pp=pd.concat([P]*k,axis=1,keys=range(k)); w_=w_.where(pp.notna()); g=np.repeat(np.arange(k),len(names))
        s=time.perf_counter(); v=vbt.Portfolio.from_orders(pp,size=w_,size_type='targetpercent',fees=.001,init_cash=1e4,cash_sharing=True,group_by=g,call_seq='auto',freq='1D',engine=eng).value(); t+=time.perf_counter()-s
    return t
s_,end,*_=R.backtrader(W,C); print("backtrader",round(s_,2),"seconds, ended",round(end),flush=True)
for _ in range(2): print('200 accounts: laicai 1 at a time',round(many(1),2),'4 at a time',round(many(4),2),'vectorbt',round(vb('numba'),2),'rust',round(vb('rust'),2),flush=True)
