import _ from 'lodash';

const MAX_LENGTH = 2000;

export default function handler(req, res) {
  const { layout, user } = req.body;
  const compiled = _.template(layout);

  if (layout.length > MAX_LENGTH) {
    return res.status(413).json({ error: 'Layout too large' });
  }

  res.status(200).json({ rendered: compiled({ user }) });
}
