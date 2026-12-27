import ejs from 'ejs';

const TEMPLATE = '<p>Hello <%= recipient %>,</p><p><%= message %></p>';

export default async function handler(req, res) {
  const { recipient, message } = req.body;
  const preview = ejs.render(TEMPLATE, {
    recipient: String(recipient ?? ''),
    message: String(message ?? ''),
  });
  res.status(200).json({ preview });
}
