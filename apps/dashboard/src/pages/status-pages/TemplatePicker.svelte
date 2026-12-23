<script lang="ts">
  interface Props {
    value: "classic" | "minimal" | "detailed";
  }
  let { value = $bindable() }: Props = $props();
  const name = $props.id();
  // Schematic wireframes: [x, y, width, height, kind].
  type Shape = [number, number, number, number, "text" | "state" | "box" | "bars"];
  const templates: { id: Props["value"]; name: string; text: string; shapes: Shape[] }[] = [
    {
      id: "classic",
      name: "Classic",
      text: "Banner, services with 90-day bars, past incidents",
      shapes: [
        [30, 8, 34, 5, "text"],
        [30, 20, 100, 11, "state"],
        [30, 37, 100, 9, "bars"],
        [30, 50, 100, 9, "bars"],
        [30, 63, 100, 9, "bars"],
        [30, 78, 60, 4, "text"],
      ],
    },
    {
      id: "minimal",
      name: "Minimal",
      text: "Overall state and a compact list",
      shapes: [
        [45, 12, 70, 8, "state"],
        [45, 30, 70, 5, "text"],
        [45, 41, 70, 5, "text"],
        [45, 52, 70, 5, "text"],
        [45, 63, 70, 5, "text"],
      ],
    },
    {
      id: "detailed",
      name: "Detailed",
      text: "Groups, uptime figures, response charts, maintenance",
      shapes: [
        [12, 8, 40, 5, "text"],
        [12, 19, 136, 9, "state"],
        [12, 34, 65, 22, "box"],
        [83, 34, 65, 22, "box"],
        [12, 62, 136, 9, "bars"],
        [12, 75, 136, 9, "bars"],
      ],
    },
  ];
</script>

<div class="templates">
  {#each templates as t (t.id)}
    <label>
      <input type="radio" {name} value={t.id} bind:group={value} />
      <svg viewBox="0 0 160 90" aria-hidden="true">
        {#each t.shapes as [x, y, w, h, kind], i (i)}
          {#if kind === "bars"}
            {#each { length: 20 }, k (k)}<rect
                class="bar"
                x={x + (k * w) / 20}
                {y}
                width={w / 20 - 1}
                height={h}
                rx="0.5"
              />{/each}
          {:else}<rect class={kind} {x} {y} width={w} height={h} rx="1.5" />{/if}
        {/each}
      </svg>
      <span class="name">{t.name}</span>
      <span class="muted small">{t.text}</span>
    </label>
  {/each}
</div>

<style>
  .templates {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: var(--sp-3);
  }
  label {
    position: relative;
    display: grid;
    align-content: start;
    padding: 0 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    cursor: pointer;
  }
  label > span {
    padding: 0 10px;
  }
  label:hover {
    border-color: var(--border-strong);
  }
  label:has(:checked) {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  label:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  input {
    position: absolute;
    opacity: 0;
  }
  svg {
    display: block;
    margin-bottom: 8px;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
  }
  .name {
    font-weight: 600;
  }
  .text {
    fill: var(--border-strong);
  }
  .state {
    fill: var(--up);
  }
  .bar {
    fill: var(--up);
    opacity: 0.55;
  }
  .box {
    fill: none;
    stroke: var(--border-strong);
  }
</style>
