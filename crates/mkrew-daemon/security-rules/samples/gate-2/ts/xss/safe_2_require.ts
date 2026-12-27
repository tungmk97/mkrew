const express = require('express') as typeof import('express');
const he = require('he') as typeof import('he');

export const feedback = express.Router();

const card = (author: string, comment: string) => `
  <blockquote>
    <p>${he.encode(comment)}</p>
    <footer>${he.encode(author)}</footer>
  </blockquote>`;

feedback.post('/preview', express.urlencoded({ extended: false }), (req, res) => {
  const author = String(req.body.author ?? 'Anonymous');
  const comment = String(req.body.comment ?? '');
  res.type('html').send(card(author, comment));
});
