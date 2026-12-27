const escapeTag = (value) => value.replace('<', '&lt;').replace('>', '&gt;');

export default function handler(req, res) {
  const referrer = escapeTag(String(req.query.from ?? 'a friend'));

  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.status(200).send(`
    <main>
      <h1>You were invited by ${referrer}</h1>
      <a href="/signup">Create your account</a>
    </main>
  `);
}
