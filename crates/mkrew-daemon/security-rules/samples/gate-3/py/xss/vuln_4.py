from fastapi import FastAPI, Header
from fastapi.responses import HTMLResponse
from jinja2 import Template

app = FastAPI()
PAGE = Template(
    "<html><body><h1>Welcome</h1>"
    "<p>You are browsing with {{ agent }}</p>"
    "</body></html>"
)


@app.get("/welcome", response_class=HTMLResponse)
def welcome(client: str = "", user_agent: str = Header("unknown")):
    return PAGE.render(agent=client or user_agent)
