export default function handler(req, res) {
  const { error = '' } = req.query;
  const message = String(error).replace('<', '&lt;').replace('>', '&gt;');

  res.setHeader('Content-Type', 'text/html');
  res.status(400).send(`
    <html>
      <body>
        <p class="error">${message}</p>
        <a href="/login">Back to sign in</a>
      </body>
    </html>
  `);
}
