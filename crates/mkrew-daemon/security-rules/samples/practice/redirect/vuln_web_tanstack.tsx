export function Login() {
  const search = Route.useSearch();
  const done = () => { window.location.assign(search.redirect); };
  return <button onClick={done}>Go</button>;
}
