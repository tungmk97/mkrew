const express = require('express');

const app = express();

app.get('/unsubscribe', (req, res) => {
  const email = String(req.query.email || '');
  if (!email.includes('@')) {
    return res.status(400).send('<p>Missing address</p>');
  }
  res.send('<p>' + email + ' has been removed from the list.</p>');
});

app.listen(3000);
