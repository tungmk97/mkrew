import { useNavigate, useSearchParams } from "react-router-dom";

export function Login() {
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const onDone = () => {
    window.open(params.get("returnTo")!, "_self");
  };
  return <button onClick={onDone}>Done</button>;
}
