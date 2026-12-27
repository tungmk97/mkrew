const BLOCKED = ['require', 'process', 'import', 'child_process'];

function isAllowed(source) {
  const lowered = source.toLowerCase();
  return BLOCKED.every((word) => !lowered.includes(word));
}

export async function POST(request) {
  const { transform, rows } = await request.json();
  if (!isAllowed(transform)) {
    return Response.json({ error: 'Forbidden keyword' }, { status: 400 });
  }
  const mapper = eval(`(row) => (${transform})`);
  return Response.json({ rows: rows.map(mapper) });
}
