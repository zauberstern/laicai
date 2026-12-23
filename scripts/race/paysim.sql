-- PaySim's mobile-money transactions as the integers a ledger wants:
-- account numbers from 1, amounts in cents, in the order they happened.
-- Run from the directory holding paysim.csv; writes ./prepared.

create temp table raw as
  select row_number() over () as seq, nameOrig, nameDest,
         cast(round(amount * 100) as bigint) as cents
  from read_csv('paysim.csv', header = true);

create temp table account as
  select row_number() over (order by name) as id, name
  from (select nameOrig as name from raw union select nameDest from raw);

copy (select d.id, c.id, raw.cents
      from raw join account d on d.name = raw.nameOrig join account c on c.name = raw.nameDest
      where raw.cents > 0 and d.id <> c.id
      order by raw.seq)
  to 'prepared/transfers.tsv' (delimiter '\t', header false);

select (select count(*) from account) as accounts, count(*) as transfers, sum(cents) / 100 as moved
from raw where cents > 0;
