const express = require('express') as typeof import('express');

export const oauth = express.Router();

interface OAuthState {
  returnTo: string;
  nonce: string;
}

function decodeState(raw: string): OAuthState {
  return JSON.parse(Buffer.from(raw, 'base64url').toString('utf8'));
}

oauth.get('/callback', (req, res) => {
  const state = decodeState(String(req.query.state));
  res.cookie('nonce_seen', state.nonce, { httpOnly: true });
  res.redirect(state.returnTo || '/');
});
