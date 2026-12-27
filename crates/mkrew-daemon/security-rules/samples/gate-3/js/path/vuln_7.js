const express = require('express');
const path = require('path');

const router = express.Router();
const ATTACHMENTS = path.resolve(__dirname, '../attachments');

function locate(ticket, filename) {
  return path.resolve(ATTACHMENTS, ticket, filename);
}

router.get('/tickets/:ticket/files/:filename', (req, res, next) => {
  const fullPath = locate(req.params.ticket, req.params.filename);
  res.download(fullPath, (err) => {
    if (err) next(err);
  });
});

module.exports = router;
