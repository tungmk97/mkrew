"use client";
export default function View() {
  const params = useSearchParams();
  const html = useMemo(() => `<b>${params.get("q")}</b>`, [params]);
  return <div dangerouslySetInnerHTML={{ __html: html }} />;
}
