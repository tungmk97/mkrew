from fastapi import FastAPI, Header
from fastapi.responses import PlainTextResponse

app = FastAPI()


@app.get("/whoami", response_class=PlainTextResponse)
def whoami(user_agent: str = Header("unknown")):
    client = user_agent.strip()
    return f"<client>{client}</client>"
