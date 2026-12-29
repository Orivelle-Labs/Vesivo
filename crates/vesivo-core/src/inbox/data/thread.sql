-- Match the normal history tie-breaks: most recent first, then first
-- observed, with message ID establishing order for a single read window.
, ranked AS (
    SELECT mid, root, row_number() OVER (ORDER BY created DESC, seen DESC, mid)-1 AS pos
    FROM visible
), summary AS (
    SELECT count(*) AS total, max(root) AS title_id,
           coalesce(max(pos) FILTER (WHERE mid=?6)/?7*?7, ?8) AS start
    FROM ranked
)
SELECT total, title_id, start, mid
FROM summary LEFT JOIN ranked ON pos>=start AND pos<start+?7
ORDER BY pos
