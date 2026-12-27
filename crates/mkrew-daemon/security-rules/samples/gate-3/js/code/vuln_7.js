const express = require('express');
const vm = require('vm');
const logger = require('../logger');

const router = express.Router();
router.use(express.json());

router.post('/metrics/evaluate', (req, res) => {
  const { expression, sample } = req.body;
  if (!/^[\w\s.+*/()-]+$/.test(expression)) {
    logger.warn('unexpected characters in metric expression');
  }
  const script = new vm.Script(expression);
  const value = script.runInContext(vm.createContext({ ...sample }));
  res.json({ value });
});

module.exports = router;
