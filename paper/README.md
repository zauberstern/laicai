# The paper

[`laicai.pdf`](laicai.pdf), *Keeping Exact Books with Inexact Agents*, and
everything it is made from.

| | |
|---|---|
| `laicai.tex`, `refs.bib` | the text and its references |
| `laicai.sty`, `fonts/`, `art/` | how it looks; the fonts are under the SIL Open Font License, `fonts/OFL.txt` |
| `figures.py` | draws the charts and writes `figures/numbers.tex` from `../docs/bench` and `data/` |
| `experiments/` | the three experiments made for the paper, and the protocol of the ones with language models |
| `data/` | what they returned, model answers included |

To build it:

```sh
python3 paper/figures.py              # numpy, scipy, matplotlib
cd paper && latexmk -xelatex laicai.tex
```

The text names a measured number as `\N{key}`. A key that `figures.py` does
not define stops the build, so such a number cannot outlive its source.

Everyone in the experiments is invented: the clients, the companies, the
memos and the bank details.
