-- Where a panel lives: its IANA time zone (e.g. "America/Los_Angeles").
--
-- Clock-type modes (clock, pong, tetris, aquarium, city) show this
-- panel's local time. A mode's own `timezone` in mode_config still
-- wins (a "Tokyo clock"); null here falls back to the device's system
-- zone, which on a stock Pi image is Europe/London.
--
-- Set from the dash (Settings → this panel) and the MCP set_timezone
-- tool. Writes also bump last_updated so drivers pick it up.

alter table public.panels
    add column if not exists timezone text;
