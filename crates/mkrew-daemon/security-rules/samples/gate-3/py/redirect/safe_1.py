from fastapi import FastAPI
from fastapi.responses import RedirectResponse

app = FastAPI()
DESTINATIONS = {"home": "/", "login": "/login", "goodbye": "/goodbye"}


@app.get("/logout")
def logout(next: str = "home"):
    response = RedirectResponse(DESTINATIONS.get(next, "/"), status_code=303)
    response.delete_cookie("session")
    return response
