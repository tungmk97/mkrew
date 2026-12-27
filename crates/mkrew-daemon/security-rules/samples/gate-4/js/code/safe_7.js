const express = require('express');
const Handlebars = require('handlebars');

const app = express();
app.use(express.urlencoded({ extended: false }));

const newsletter = Handlebars.compile('<section><h1>{{heading}}</h1><p>Preview only</p></section>');

app.post('/newsletter/preview', (req, res) => {
  res.json({ html: newsletter({ heading: String(req.body.heading || 'News') }) });
});

app.listen(4000);
