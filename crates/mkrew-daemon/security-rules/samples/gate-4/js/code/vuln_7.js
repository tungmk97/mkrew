const express = require('express');
const pug = require('pug');

const app = express();
app.use(express.urlencoded({ extended: false }));

app.post('/newsletter/preview', (req, res) => {
  const heading = req.body.heading || 'News';
  if (/<script/i.test(heading)) {
    return res.status(400).json({ error: 'Scripts are not allowed' });
  }
  const source = `section\n  h1 ${heading}\n  p Preview only`;
  res.json({ html: pug.render(source) });
});

app.listen(4000);
