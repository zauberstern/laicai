-- One quarter of SEC Form N-PORT, turned into the three files every engine
-- in the comparison reads. Run from the directory holding the parquet
-- files; writes ./prepared.
--
-- Funds report long and short positions, derivatives and leverage. The
-- question asked of every engine is the long book: each fund's positive
-- holdings as shares of their own total, in parts per billion, rounded
-- down. The shares are integers before any engine sees them, so no
-- engine's answer depends on how another one parses a decimal.

create temp table filing as
  select SERIES_LEI as lei, max(ACCESSION_NUMBER) as accession, any_value(SERIES_NAME) as name
  from 'FUND_REPORTED_INFO.parquet'
  where length(SERIES_LEI) = 20
  group by 1;

create temp table fund as
  select row_number() over (order by lei) - 1 as fund, lei, accession, name from filing;

create temp table held as
  select f.fund,
         case
           when length(h.ISSUER_LEI) = 20 then h.ISSUER_LEI
           when length(h.ISSUER_CUSIP) = 9 and h.ISSUER_CUSIP <> '000000000' then 'cusip:' || h.ISSUER_CUSIP
           else 'name:' || upper(trim(coalesce(h.ISSUER_NAME, '')))
         end as key,
         any_value(h.ISSUER_NAME) as name,
         sum(h.CURRENCY_VALUE) as value
  from 'FUND_REPORTED_HOLDING.parquet' h
  join fund f on f.accession = h.ACCESSION_NUMBER
  where h.CURRENCY_VALUE > 0 and h.CURRENCY_CODE = 'USD'
  group by 1, 2;

-- A fund that lists itself is a filing error; nothing looks through it.
delete from held using fund where held.fund = fund.fund and held.key = fund.lei;

create temp table issuer as
  select row_number() over (order by key) - 1 as issuer, key, any_value(name) as name
  from held where key not in (select lei from fund)
  group by key;

create temp table edge as
  select h.fund,
         c.fund as child_fund,
         i.issuer as child_issuer,
         cast(floor(h.value * 1000000000 / sum(h.value) over (partition by h.fund)) as bigint) as ppb
  from held h
  left join fund c on c.lei = h.key
  left join issuer i on i.key = h.key;

-- Funds that hold each other. laicai looks through them
-- (docs/decisions, "A ring of funds is solved"), and scripts/real/rings.py
-- races it on the filings as they are. The race in run.py asks engines that
-- follow a path to its end, so for it the smaller stake of two funds that
-- hold each other is left out, and reported.
copy (select fund, case when child_fund is null then 'i' else 'f' end, coalesce(child_fund, child_issuer), ppb
      from edge where ppb > 0 order by 1, 2, 3)
  to 'prepared/edges-as-filed.tsv' (delimiter '\t', header false);

create temp table ringed as
  select e.fund, e.child_fund, e.ppb from edge e join edge r
    on e.child_fund = r.fund and r.child_fund = e.fund
  where e.ppb < r.ppb or (e.ppb = r.ppb and e.fund > r.fund);
delete from edge using ringed where edge.fund = ringed.fund and edge.child_fund = ringed.child_fund;

copy (select fund, replace(name, chr(9), ' ') as name from fund order by fund)
  to 'prepared/funds.tsv' (delimiter '\t', header false, quote '');
copy (select issuer, replace(coalesce(name, key), chr(9), ' ') as name from issuer order by issuer)
  to 'prepared/issuers.tsv' (delimiter '\t', header false, quote '');
copy (select fund, case when child_fund is null then 'i' else 'f' end, coalesce(child_fund, child_issuer), ppb
      from edge where ppb > 0 order by 1, 2, 3)
  to 'prepared/edges.tsv' (delimiter '\t', header false);

select (select count(*) from fund) as funds, (select count(*) from issuer) as issuers,
       (select count(*) from edge where ppb > 0) as holdings,
       (select count(*) from edge where ppb > 0 and child_fund is not null) as fund_in_fund,
       (select count(*) from ringed) as rings_cut;
