const EXPRESSION = /^\s*(-?\d+(?:\.\d+)?)\s*([-+*/])\s*(-?\d+(?:\.\d+)?)\s*$/;

function calculate(left, operator, right) {
  switch (operator) {
    case '+':
      return left + right;
    case '-':
      return left - right;
    case '*':
      return left * right;
    default:
      return left / right;
  }
}

export default function handler(req, res) {
  const match = EXPRESSION.exec(String(req.body.formula));
  if (!match) {
    return res.status(422).json({ error: 'Not a formula' });
  }
  const [, left, operator, right] = match;
  res.status(200).json({ value: calculate(Number(left), operator, Number(right)) });
}
