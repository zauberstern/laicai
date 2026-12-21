# 0002: Refusals are entries in the signed log

Status: accepted (2026-12-20)

When the gateway refuses a call, it appends a record of the refusal to the
log and signs a head over it, exactly as it does for an answer. The record
holds the tool, the reason (cut to 240 characters, because a reason can
quote what the caller sent) and the time.

An audit trail that only records successes cannot answer the question an
incident review asks first: what did the agent *try*? A prompt injection
that fails leaves no trace in the books, by design. It should leave one
in the log.

Cost: one signature per refusal, so a caller who sends nothing but
nonsense makes the log grow. The reason is bounded and a line is at most
1 MiB before it is rejected unread, which bounds the growth per request.

A refusal's key includes its position in the log, so no refusal supersedes
another in the freshness map and the key never repeats across restarts.

Would change if: refusals needed to be kept apart from answers for
retention reasons. Then they get a second log, not no log.
