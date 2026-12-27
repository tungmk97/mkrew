import { useSearchParams, useNavigate } from "react-router-dom";

export default function Back() {
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const raw = params.get("from") || "/";
  const url = new URL(raw, window.location.origin);
  const safe = url.origin === window.location.origin ? url.pathname + url.search : "/";
  return <button onClick={() => navigate(safe)}>Back</button>;
}
