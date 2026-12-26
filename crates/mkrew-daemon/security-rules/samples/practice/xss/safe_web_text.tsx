"use client";
export default function View() {
  const params = useSearchParams();
  return <p title={params.get("q") ?? ""}>{params.get("q")}</p>;
}
