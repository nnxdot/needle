"""The rest of the test copy for the computer pictures: the made-up Lantern plugin turned on,
Inter for text and titles (Linux has no Segoe UI, Needle's Plain font), and the playlists
Late drives and Sunday coffee.

python extras.py <data folder>   (after the scan; copy lantern/ into <data>/plugins/ first)"""
import json, os, sqlite3, sys, time, uuid

db = sqlite3.connect(os.path.join(sys.argv[1], 'library.db'))
db.execute("INSERT OR REPLACE INTO settings VALUES ('plugins_enabled', ?)", [json.dumps(['lantern'])])
row = db.execute("SELECT value FROM settings WHERE key='settings'").fetchone()
settings = json.loads(row[0]) if row else {}
settings.update(display_font='own:Inter', text_font='inter')
db.execute("INSERT OR REPLACE INTO settings VALUES ('settings', ?)", [json.dumps(settings)])


def ids(artists):
    q = ','.join('?' * len(artists))
    return [r[0] for r in db.execute(
        f"SELECT id FROM tracks WHERE artist IN ({q}) ORDER BY artist, album, json_extract(data,'$.track')",
        artists)]


for name, artists in [('Late drives', ['Oda Lind', 'Pixel Choir', 'Sol Arden']),
                      ('Sunday coffee', ['Hana Mori', 'Juniper Bay', 'Fern & Field'])]:
    pid = str(uuid.uuid4())
    data = {'id': pid, 'name': name, 'query': None, 'track_ids': ids(artists), 'updated_at': int(time.time())}
    db.execute("INSERT INTO playlists VALUES (?,?,?)", [pid, name, json.dumps(data)])
db.commit()
print('tracks', db.execute('SELECT count(*) FROM tracks').fetchone()[0])
