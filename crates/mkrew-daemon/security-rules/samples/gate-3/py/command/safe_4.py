import subprocess
from enum import Enum

from fastapi import FastAPI

app = FastAPI()


class Service(str, Enum):
    nginx = "nginx"
    redis = "redis-server"
    postgres = "postgresql"


@app.get("/services/{service}/status")
def service_status(service: Service):
    completed = subprocess.run(
        f"systemctl is-active {service.value}",
        shell=True,
        capture_output=True,
        text=True,
    )
    return {"service": service.value, "state": completed.stdout.strip()}
