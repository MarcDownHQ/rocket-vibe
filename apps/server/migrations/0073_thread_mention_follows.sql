-- A direct mention in a thread makes its reader follow it, and a room's mention
-- counters stop including thread replies (docs/protocol/READ_STATE.md). Mentions
-- still unread get their follow here, so none disappears from every list.
UPDATE instance SET position=position+1 WHERE singleton;

INSERT INTO thread_follows(root_id,room_id,user_id,present,revision)
SELECT DISTINCT m.reply_to,m.room_id,p.user_id,true,i.position
FROM message_mentions p
JOIN messages m ON m.id=p.message_id AND m.reply_to IS NOT NULL AND NOT m.deleted
JOIN room_read_states s ON s.room_id=m.room_id AND s.user_id=p.user_id
LEFT JOIN thread_read_states t ON t.root_id=m.reply_to AND t.user_id=p.user_id
CROSS JOIN instance i
WHERE i.singleton AND p.kind='direct'
  AND m.position>GREATEST(s.reply_position,COALESCE(t.position,0))
ON CONFLICT DO NOTHING;

-- Clients refuse two different counts under one version.
UPDATE room_read_states SET revision=(SELECT position FROM instance WHERE singleton);
