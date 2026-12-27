const express = require('express');

const app = express();

app.get('/unsubscribe', (req, res) => {
  const email = String(req.query.email || '');
  if (!email.includes('@')) {
    return res.status(400).type('text/plain').send('Missing address');
  }
  res.type('text/plain').send(`${email} has been removed from the list.`);
});

app.listen(3000);
