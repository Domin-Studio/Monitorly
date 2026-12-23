class Clock {
  /** Advances every 15 seconds so that relative times stay correct. */
  now = $state(Date.now());
  constructor() {
    setInterval(() => (this.now = Date.now()), 15_000);
  }
}
export const clock = new Clock();
