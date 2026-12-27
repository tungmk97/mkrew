import { useSearchParams } from "next/navigation";
export default function Page() {
  const params = useSearchParams();
  return <div dangerouslySetInnerHTML={{ __html: params.get("msg") ?? "" }} />;
}
