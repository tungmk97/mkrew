import DOMPurify from "dompurify";
import { useSearchParams } from "next/navigation";
export default function Page() {
  const msg = useSearchParams().get("msg") ?? "";
  return (
    <div title={msg}>
      {msg}
      <p dangerouslySetInnerHTML={{ __html: DOMPurify.sanitize(msg) }} />
    </div>
  );
}
