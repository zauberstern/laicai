# 0010: Evidence is checked, not trusted

Status: accepted (2026-12-21)

A booking usually starts as a document: a dividend notice, a statement
line. Something reads it, and that something can misread a digit. We do
not run the reader and do not want to; a model that reads untrusted
documents belongs in quarantine, outside the agent's context.

What we can do is check its work. `propose_booking` accepts `evidence`:
for each field, the byte range in the sealed document where the figure
stands, and how sure the reader was. The gateway opens the document
itself and holds each field against its place. The place must state the
figure exactly, in German or English notation. `87,04` does not state
87.40, and a proposal that claims it does is refused before it is ever a
reservation. A field nobody cited, or one read with less than 90 %
confidence, goes to a person with the doubt named.

A booking backed by a document still goes to review. Evidence shows the
figures were copied faithfully. It says nothing about whether the
document should be believed.

The agent learns one thing from this: whether its own figures match the
document at the places it named. That is a narrow channel out of a
sealed text, and we accept it. The words still never reach the model.

Cost: byte offsets tie evidence to one exact copy of the document.
Re-extracting after the text changes means new offsets.
