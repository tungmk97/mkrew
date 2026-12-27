import { useSearchParams } from "react-router-dom";
export function Back() {
  const [query] = useSearchParams();
  function go() {
    window.location.assign(query.get("back") ?? "/");
  }
  return <button onClick={go}>Back</button>;
}
