#!/usr/bin/env python3
"""Rule 08 in NautilusTrader 1.231, whose newer engine does funding and liquidation by itself.

    rival_nautilus.py DATA LAICAI WORKDIR OUT standard     the Sunday account, 2023 to 2026, in its standard engine
    rival_nautilus.py DATA LAICAI WORKDIR OUT newer        2026 on every weekday at 1 to 5 times, in its newer one

After weekdays.py. The standard engine has no funding of its own: the module
below pays it. The newer one (nautilus_pyo3) settles funding and closes accounts
itself, at the same 5% margin; its time grows so fast with the days that it was
given 2026 alone. Both hear a day's closes one coin after another, and only of
coins that are held or wanted.
"""
import json, multiprocessing as mp, sys, time, pandas as pd, winner as w; pd.set_option("future.infer_string", False)   # twice as fast in its trade recorder
from decimal import Decimal
import nautilus_trader.core.nautilus_pyo3 as p
from nautilus_trader.backtest.engine import BacktestEngine, BacktestEngineConfig
from nautilus_trader.backtest.modules import SimulationModule
from nautilus_trader.config import LoggingConfig, SimulationModuleConfig, StrategyConfig
from nautilus_trader.model.currencies import USDT as TETHER
from nautilus_trader.model.objects import Currency
from nautilus_trader.model.enums import AccountType, OmsType, OrderSide, CurrencyType
from nautilus_trader.model.data import QuoteTick
from nautilus_trader.model.identifiers import InstrumentId, Symbol, Venue
from nautilus_trader.model.instruments import CryptoPerpetual
from nautilus_trader.model.objects import Money, Price, Quantity
from nautilus_trader.trading.strategy import Strategy
V1=Venue("BINANCE"); COIN=Currency.from_str("BTC")
class Funding(SimulationModule):
    def __init__(self): super().__init__(SimulationModuleConfig()); 
    def process(self, ts): pass
    def log_diagnostics(self, l): pass
    def reset(self): pass
class S1(Strategy):
    def __init__(self, days, mod, inst, times):
        super().__init__(StrategyConfig(order_id_tag="1")); self.days=days; self.mod=mod; self.inst=inst; self.x=times; self.i=0; self.pos={}; self.last={}; self.eq=[]; self.gone=None
    def on_start(self):
        for k,(d,_,_) in enumerate(self.days):
            t=pd.Timestamp(str(d),tz="UTC")+pd.Timedelta(hours=1); self.clock.set_time_alert(f"d{k}", t, self.day); self.clock.set_time_alert(f"n{k}", t+pd.Timedelta(hours=1), self.note)
    def equity(self):
        a=self.portfolio.account(V1); b=float(a.balance_total(TETHER).as_double()); u=self.portfolio.unrealized_pnls(V1).get(TETHER); return b+(u.as_double() if u is not None else 0.)
    def go(self, j, units):
        i=self.inst[j]; now=self.pos.get(j,0); d=units-now
        if d==0: return
        o=self.order_factory.market(i.id, OrderSide.BUY if d>0 else OrderSide.SELL, Quantity(abs(d)/1e6, 6)); self.submit_order(o)
    def on_order_filled(self, e):
        j=int(str(e.instrument_id.symbol)[1:]); q=round(float(e.last_qty)*1e6); self.pos[j]=self.pos.get(j,0)+(q if e.order_side==OrderSide.BUY else -q)
        if self.pos[j]==0: del self.pos[j]
    def on_order_rejected(self, e): self.bad=getattr(self,'bad',0)+1
    def on_order_denied(self, e): self.bad=getattr(self,'bad',0)+1; self.why=e.reason
    def day(self, ev):
        d,p,want=self.days[self.i]; self.i+=1; fund=0
        for j,u in list(self.pos.items()):
            if j in p: f=int(p[j].split(',')[5])/1e9; fund-=u/1e6*self.last[j]*f
        if fund: self.mod.exchange.adjust_account(Money(fund, TETHER))
        for j in list(self.pos):
            if j not in p: self.go(j,0)
        if want is not None and self.equity()>0:
            e=self.equity()
            goal={j:int(e*v*self.x*1e-6/(int(p[j].split(',')[4])/1e9)*1e6) for j,v in want.items()}
            for j in list(self.pos):
                if j not in goal: self.go(j,0)
            for j,u in sorted(goal.items(), key=lambda a:a[1]): self.go(j,u)
        for j,l in p.items(): self.last[j]=int(l.split(',')[4])/1e9
    def note(self, ev): self.eq.append(self.equity())
def standard(day, times, funding=True):
    days=w.DAYS[day]
    if not funding: days=[[d,{j:l[:l.rindex(',')]+',0' for j,l in p.items()},x] for d,p,x in days]
    held=set(); used=set()
    for _,p,x in days: used|=set(x or ())
    en=BacktestEngine(BacktestEngineConfig(logging=LoggingConfig(log_level="ERROR",bypass_logging=True))); mod=Funding()
    en.add_venue(V1,OmsType.NETTING,AccountType.MARGIN,[Money(10000,TETHER)],base_currency=None,default_leverage=Decimal(1),modules=[mod])
    inst={}
    for j in used:
        iid=InstrumentId(Symbol(f"C{j}"),V1); inst[j]=CryptoPerpetual(iid,Symbol(f"C{j}"),COIN,TETHER,TETHER,False,9,6,Price(1e-9,9),Quantity(1e-6,6),0,0,margin_init=Decimal("0.05"),margin_maint=Decimal("0.05"),maker_fee=Decimal("0.001"),taker_fee=Decimal("0.001")); en.add_instrument(inst[j])
    ticks=[]; big=Quantity(1e9,6)
    for d,p,x in days:
        ts=pd.Timestamp(str(d),tz="UTC").value
        for j,l in p.items():
            if j in used: c=Price(int(l.split(',')[4])/1e9,9); ticks.append(QuoteTick(inst[j].id,c,c,big,big,ts,ts))
    s=S1(days,mod,inst,times); en.add_data(ticks); en.add_strategy(s); t=time.perf_counter(); en.run(end=pd.Timestamp(str(days[-1][0]),tz="UTC")+pd.Timedelta(hours=3)); t=time.perf_counter()-t
    r=dict(weekday=day,level=times,funding=funding,seconds=round(t,2),days=len(s.eq),ended=s.eq[-1],least=min(s.eq),bad=getattr(s,'bad',0),why=str(getattr(s,'why',''))[:120],ticks=len(ticks)); en.dispose(); return r

def slim(days):
    held=set(); out=[]
    for d,p,x in days:
        now=held|set(x or ()); out.append([d,{j:p[j] for j in sorted(now&p.keys())},x])
        if x is not None: held=set(x)
        held&=p.keys()
    return out

VENUE=p.Venue("BINANCE"); USDT=p.Currency.from_str("USDT"); BTC=p.Currency.from_str("BTC"); MIN=60*10**9
class S2(p.Strategy):
    def __new__(cls,*a,**k): return super().__new__(cls,p.StrategyConfig(order_id_tag="1",log_events=False,log_commands=False))
    def __init__(self,*a,**k): pass
    def setup(self,days,inst,x): self.days=days; self.inst=inst; self.x=x; self.i=0; self.pos={}; self.eq=[]; self.bad=0; self.fills=0; self.liq=[]; self.err=None
    def on_start(self):
        self.arm(0)
    def arm(self,k):
        if k<len(self.days):
            t=pd.Timestamp(str(self.days[k][0]),tz="UTC").value; self.clock.set_time_alert_ns(f"d{k}",t+10*MIN); self.clock.set_time_alert_ns(f"n{k}",t+20*MIN)
    def equity(self):
        a=self.portfolio.account(VENUE); b=a.balance_total(USDT).as_double(); u=self.portfolio.unrealized_pnls(VENUE).get(USDT); return b+(u.as_double() if u is not None else 0.)
    def go(self,j,units):
        d=units-self.pos.get(j,0)
        if d: self.submit_order(self.order_factory.market(self.inst[j].id,p.OrderSide.BUY if d>0 else p.OrderSide.SELL,p.Quantity(abs(d)/1e6,6)))
    def on_order_filled(self,e):
        self.fills+=1; j=int(str(e.instrument_id.symbol)[1:]); q=round(e.last_qty.as_double()*1e6); self.pos[j]=self.pos.get(j,0)+(q if e.order_side==p.OrderSide.BUY else -q)
        if self.pos[j]==0: del self.pos[j]
    def on_order_rejected(self,e): self.bad+=1; self.err=str(e)
    def on_order_denied(self,e): self.bad+=1; self.err=str(e)
    def on_time_event(self,ev):
        try:
            if ev.name[0]=='n':
                self.arm(len(self.eq)+1)
                self.eq.append((self.days[len(self.eq)][0],self.equity(),len(self.pos))); return
            d,q,want=self.days[self.i]; self.i+=1; ids=self.cache.positions_open() if hasattr(self.cache,'positions_open') else None
            real={int(str(o.instrument_id.symbol)[1:]) for o in ids} if ids is not None else set(self.pos)
            if set(self.pos)-real: self.liq.append((d,len(self.pos),len(real))); [self.pos.pop(j) for j in set(self.pos)-real]
            for j in list(self.pos):
                if j not in q: self.go(j,0)
            if want is not None:
                e=self.equity()
                if e<=0: return
                goal={j:int(e*v*self.x*1e-6/(int(q[j].split(',')[4])/1e9)*1e6) for j,v in want.items()}
                for j in list(self.pos):
                    if j not in goal: self.go(j,0)
                for j,u in sorted(goal.items(),key=lambda a:a[1]): self.go(j,u)
        except Exception as x: self.err=repr(x); raise
def newer(day,x,liq=True):
    days=w.DAYS[day]; used=set().union(*[set(v or ()) for *_,v in days])
    en=p.BacktestEngine(p.BacktestEngineConfig(bypass_logging=True,run_analysis=False))
    en.add_venue(VENUE,p.OmsType.NETTING,p.AccountType.MARGIN,[p.Money(10000,USDT)],default_leverage=1.0,liquidation_enabled=liq); inst={}
    for j in used:
        i=p.InstrumentId.from_str(f"C{j}.BINANCE"); inst[j]=p.CryptoPerpetual(i,p.Symbol(f"C{j}"),BTC,USDT,USDT,False,9,6,p.Price(1e-9,9),p.Quantity(1e-6,6),0,0,margin_init=Decimal("0.05"),margin_maint=Decimal("0.05"),maker_fee=Decimal("0.001"),taker_fee=Decimal("0.001")); en.add_instrument(inst[j])
    data=[]; big=p.Quantity(1e9,6)
    for k,(d,q,_) in enumerate(days):
        ts=pd.Timestamp(str(d),tz="UTC").value
        for j,l in q.items():
            if j in used:
                f=l.split(',')
                if k: data.append(p.FundingRateUpdate(inst[j].id,Decimal(f[5])/10**9,ts-2*MIN,ts-2*MIN,None,ts-MIN))
        for j,l in q.items():
            if j in used: c=p.Price(int(l.split(',')[4])/1e9,9); data.append(p.QuoteTick(inst[j].id,c,c,big,big,ts,ts))
    s=S2(); s.setup(days,inst,x); en.add_data(data); en.add_strategy(s); t=time.perf_counter(); en.run(end=pd.Timestamp(str(days[-1][0]),tz="UTC").value+30*MIN); t=time.perf_counter()-t
    return dict(weekday=day,level=x,seconds=round(t,2),days=len(s.eq),ended=s.eq[-1][1] if s.eq else None,least=min((e[1] for e in s.eq),default=None),bad=s.bad,fills=s.fills,liq=s.liq[:4],err=str(s.err)[:300],closed=next((e[0] for e in s.eq[5:] if e[2]==0),None)),s

def year(a):
    d,x=a; w.begin(sys.argv); days=[z for z in w.DAYS[d] if z[0]>=20260101]; k=next(i for i,z in enumerate(days) if z[2] is not None); days=w.DAYS[d]=slim(days[k:])
    path=f"{w.WORK}/year-{d}-{x}.tape"; w.write(path,days,[z[2] for z in days],x); l,e=w.replay(path); r,s=newer(d,x); eq=[round(v[1],2) for v in s.eq]
    return dict(weekday=w.WEEK[d],level=x,nautilus=dict(ended=eq[-1],least=min(eq),empty_from=r["closed"],seconds=r["seconds"]),laicai=dict(ended=e["ended"]/1e6,ruined=e["ruined"],least=min(v["after"] for v in l)/1e6),gap_dollars=None if e["ruined"] else max(abs(b[1]-v["after"]/1e6) for b,v in zip(s.eq,l)))
if __name__=="__main__":
    w.begin(sys.argv)
    if sys.argv[5]=="standard": w.DAYS[6]=slim(w.DAYS[6]); print(json.dumps([standard(6,1.) for _ in range(3)],indent=0))
    else:
        with mp.get_context("spawn").Pool(4) as q: json.dump(q.map(year,[(d,x) for x in w.LEVELS for d in range(7)],chunksize=1),open(f"{w.OUT}/rivals-2026.json","w"),indent=0)
