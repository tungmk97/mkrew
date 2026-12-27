"use client";
export default function View() {
  const params = useSearchParams();
  const back = params.get("back") ?? "/";
  return <a href={back}>Back</a>;
}
