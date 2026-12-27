const express = require('express');
const path = require('path');
const fs = require('fs');

const router = express.Router();
const UPLOAD_DIR = path.join(__dirname, 'uploads');

router.get('/attachments', (req, res) => {
  const filePath = path.join(UPLOAD_DIR, req.query.name);

  fs.readFile(filePath, 'utf8', (err, contents) => {
    if (err) {
      return res.status(404).json({ error: 'not found' });
    }
    res.type('text/plain').send(contents);
  });
});

module.exports = router;
