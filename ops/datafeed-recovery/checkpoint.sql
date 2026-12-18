-- Canonical UTC JSON shared by the maintenance checkpoint and the locked import.
SELECT jsonb_build_object(
    'messages', count(*),
    'last_poll', max(enqueued_at),
    'latest_message', (SELECT id FROM public.datafeed_messages ORDER BY processed_at DESC,id DESC LIMIT 1),
    'last_version', (SELECT max(updated_at) FROM public.datafeed_payloads)
) FROM public.datafeed_messages
