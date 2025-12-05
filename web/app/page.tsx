import RefreshButton from './components/RefreshButton';

export const dynamic = 'force-dynamic';

type Entry = {
  id: number;
  card_id: string;
  label: string | null;
  start_time: string;
  end_time: string | null;
};

async function fetchEntries(): Promise<Entry[]> {
  const baseUrl = process.env.API_BASE_URL ?? 'http://127.0.0.1:8080';
  const response = await fetch(`${baseUrl}/api/entries?limit=200`, {
    cache: 'no-store'
  });

  if (!response.ok) {
    throw new Error(`Konnte Daten nicht laden (${response.status})`);
  }

  const entries = (await response.json()) as Entry[];
  return entries;
}

function formatTime(value: string) {
  const date = new Date(value);
  return new Intl.DateTimeFormat('de-DE', {
    dateStyle: 'short',
    timeStyle: 'short'
  }).format(date);
}

function formatDuration(entry: Entry) {
  if (!entry.end_time) {
    return 'läuft';
  }

  const start = new Date(entry.start_time).getTime();
  const end = new Date(entry.end_time).getTime();
  const durationMinutes = Math.max(0, Math.round((end - start) / 60000));
  const hours = Math.floor(durationMinutes / 60);
  const minutes = durationMinutes % 60;

  return `${hours}h ${minutes}m`;
}

function summarize(entries: Entry[]) {
  const open = entries.filter((entry) => !entry.end_time).length;
  const totalMinutes = entries.reduce((acc, entry) => {
    if (!entry.end_time) {
      return acc;
    }
    const start = new Date(entry.start_time).getTime();
    const end = new Date(entry.end_time).getTime();
    return acc + Math.max(0, Math.round((end - start) / 60000));
  }, 0);

  return {
    open,
    totalHours: (totalMinutes / 60).toFixed(1)
  };
}

export default async function HomePage() {
  const entries = await fetchEntries();
  const summary = summarize(entries);

  return (
    <main>
      <h1>Huthcard Arbeitszeiten</h1>
      <h2>Live-Übersicht der erfassten Buchungen</h2>

      <div className="controls">
        <RefreshButton />
        <span>Aktive Buchungen: <strong>{summary.open}</strong></span>
        <span>Summe abgeschlossene Stunden: <strong>{summary.totalHours}</strong></span>
      </div>

      <div className="table-wrapper">
        <table>
          <caption>Letzte Ereignisse</caption>
          <thead>
            <tr>
              <th>Person / Karte</th>
              <th>Start</th>
              <th>Ende</th>
              <th>Status</th>
              <th>Dauer</th>
            </tr>
          </thead>
          <tbody>
            {entries.length === 0 && (
              <tr>
                <td className="empty" colSpan={5}>
                  Noch keine Einträge vorhanden.
                </td>
              </tr>
            )}
            {entries.map((entry) => (
              <tr key={entry.id}>
                <td>
                  <strong>{entry.label ?? entry.card_id}</strong>
                  {entry.label ? <div className="muted">{entry.card_id}</div> : null}
                </td>
                <td>{formatTime(entry.start_time)}</td>
                <td>{entry.end_time ? formatTime(entry.end_time) : '—'}</td>
                <td>
                  <span className={`badge ${entry.end_time ? 'badge-closed' : 'badge-open'}`}>
                    {entry.end_time ? 'abgeschlossen' : 'läuft'}
                  </span>
                </td>
                <td>{formatDuration(entry)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </main>
  );
}
