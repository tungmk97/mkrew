"use client";
export default function View() {
  const location = useLocation();
  const params = useSearchParams();
  return <p>{location.pathname}{params.get("q")}</p>;
}
