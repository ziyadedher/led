-- Demo data for Supabase preview branches ONLY (production is never
-- seeded). Gives a PR's Vercel preview something to show without
-- touching the real fleet: these panels have no drivers, so nothing
-- physical changes when you click around.
--
-- The two "live" panels get a far-future last_seen so the dash treats
-- them as online; "demo-away" is a normal offline panel.

insert into public.panels (name, description, mode, mode_config, last_seen, brightness)
values
    ('demo-home', 'Preview-only demo panel', 'tetris', '{}'::jsonb, now() + interval '10 years', 1.0),
    ('demo-desk', 'Preview-only demo panel', 'aquarium', '{}'::jsonb, now() + interval '10 years', 0.7),
    ('demo-away', 'Preview-only demo panel (offline)', 'text', '{}'::jsonb, now() - interval '3 days', 1.0)
on conflict (name) do nothing;

insert into public.entries (panel_id, "order", data)
select p.id, v.ord, v.data::jsonb
from public.panels p
cross join (values
    (0, '{"text": "hello from the preview", "options": {"color": {"Rainbow": {"speed": 16, "is_per_letter": true}}, "marquee": {"speed": 3}}}'),
    (1, '{"text": "nothing here is real", "options": {"color": {"Rgb": {"r": 255, "g": 138, "b": 44}}, "marquee": {"speed": 0}}}')
) as v(ord, data)
where p.name = 'demo-away';
