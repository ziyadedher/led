-- Make the anon role's table privileges explicit.
--
-- Production got them implicitly from the project's default privileges
-- when the tables were first created. Freshly provisioned databases —
-- Supabase preview branches in particular — don't, so the dash's anon
-- key hit `42501 permission denied for table panels` there even though
-- the permissive RLS policies (see 20260427000001_initial.sql) allow it.
--
-- GRANT is idempotent, so this is a no-op where the privileges exist.
-- Access is still governed by RLS; tightening that is the auth work.

grant select, insert, update, delete on table public.panels to anon;
grant select, insert, update, delete on table public.entries to anon;
