-- The directory, hit lookup and history page share exactly the same rows.
-- Keep the thread-index predicate in sync with messages.sql.
SELECT message_id AS mid, first_seen_ms AS seen,
       json_extract(message_json,'$.threadId') AS tid,
       json_extract(message_json,'$.createTimeMs') AS created,
       CASE WHEN coalesce(json_extract(message_json,'$.parentId'),'')=''
                 AND coalesce(json_extract(message_json,'$.rootId'),'') IN ('',message_id)
            THEN message_id END AS root,
       message_json AS msg
FROM messages
WHERE account_key=?1 AND chat_id=?2
  AND CASE WHEN json_valid(message_json) THEN json_type(message_json,'$.threadId') END='text'
  AND tid GLOB 'omt_?*' AND length(tid)<=160 AND tid NOT GLOB '*[^A-Za-z0-9_-]*'
  AND json_extract(message_json,'$.chatId')=chat_id
  AND json_extract(message_json,'$.messageId')=message_id
  AND json_type(message_json,'$.createTimeMs')='integer' AND created BETWEEN ?3 AND ?4
  AND NOT coalesce(json_extract(message_json,'$.deleted'),0)
  AND NOT coalesce(json_extract(message_json,'$.bodyDeleted'),0)
