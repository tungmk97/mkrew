import { useLocation } from "react-router-dom";
export function A() {
  const { hash } = useLocation();
  return <div dangerouslySetInnerHTML={{ __html: decodeURIComponent(hash) }} />;
}
