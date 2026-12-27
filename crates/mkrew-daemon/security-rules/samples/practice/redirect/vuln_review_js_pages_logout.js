export default function handler(req, res) {
  res.setHeader("Set-Cookie", "session=; Max-Age=0; Path=/");
  const returnTo = req.query.returnTo || "/";
  res.redirect(307, returnTo);
}
