import { mount } from "svelte";
import "../../src/styles/base.css";
import "../../src/ui/control.css";
import { session } from "../../src/lib/session.svelte";
import Harness from "./Harness.svelte";

const query = new URLSearchParams(location.search);
document.documentElement.dataset.theme = query.get("theme") ?? "light";
session.orgId = "org_1";
mount(Harness, { target: document.getElementById("app")!, props: { pageId: query.get("page") ?? "stp_1" } });
