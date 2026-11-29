-- Server-maintained "mode_config last changed" timestamp.
--
-- Every dash write bumps panels.last_updated, including the tiny ones
-- (pause, off, brightness, flash, entry edits). The driver's cheap
-- probe only sees last_updated, so each of those used to trigger a
-- full `select *` of the row — which in gif/image/paint mode is a
-- multi-MB mode_config, re-downloaded unchanged (Supabase egress) and
-- re-parsed on the Pi.
--
-- With this column the driver probes `last_updated,config_updated_at`
-- and, when only last_updated moved, fetches the small columns and
-- keeps the mode_config it already holds. Drivers detect the column
-- at runtime (PostgREST 400 on an unknown column → legacy full-row
-- pulls; a missing column is re-checked hourly), so this can be applied
-- before or after the fleet updates without restarting drivers.
--
-- The trigger is `BEFORE UPDATE OF mode_config`: it only runs when an
-- UPDATE names mode_config in its SET list, so heartbeat (last_seen)
-- and small-column writes never pay for a jsonb comparison. Rewriting
-- an identical config doesn't move the timestamp.

alter table public.panels
    add column if not exists config_updated_at timestamptz not null default now();

create or replace function public.panels_touch_config_updated_at()
returns trigger
language plpgsql
as $$
begin
    if new.mode_config is distinct from old.mode_config then
        new.config_updated_at := now();
    end if;
    return new;
end;
$$;

drop trigger if exists panels_touch_config_updated_at on public.panels;
create trigger panels_touch_config_updated_at
    before update of mode_config on public.panels
    for each row
    execute function public.panels_touch_config_updated_at();
