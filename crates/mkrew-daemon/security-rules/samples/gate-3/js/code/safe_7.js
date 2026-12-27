const express = require('express');
const vm = require('vm');

const router = express.Router();
router.use(express.json());

const summarize = new vm.Script('values.reduce((sum, v) => sum + v, 0) / values.length');

router.post('/metrics/average', (req, res) => {
  const values = [].concat(req.body.values ?? []).map(Number);
  if (values.length === 0) {
    return res.sendStatus(400);
  }
  const average = summarize.runInNewContext({ values }, { timeout: 50 });
  res.json({ average });
});

module.exports = router;
