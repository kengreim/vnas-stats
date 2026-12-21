export function Methodology() {
  return (
    <section class="panel" id="counting">
      <h2>How we count time</h2>
      <p class="sub">
        Controller hours add up across people. In Iron Mic, each minute counts once for the callsign
        group, even when several sectors are open.
      </p>
      <div class="example">
        <h3>Two Oakland sectors, one Iron Mic score</h3>
        <div
          class="timeline"
          role="img"
          aria-label="One controller works from 18 to 20 UTC and another from 19 to 21. Oakland Center has continuous coverage for three hours."
        >
          <span></span>
          <div class="scale">
            <span>18:00</span>
            <span>19:00</span>
            <span>20:00</span>
            <span>21:00</span>
          </div>
          <span></span>
          <span>OAK_33_CTR</span>
          <div class="track">
            <i class="first"></i>
          </div>
          <span>2h</span>
          <span>OAK_35_CTR</span>
          <div class="track">
            <i class="overlap"></i>
          </div>
          <span>2h</span>
          <b>OAK_CTR</b>
          <div class="track">
            <i class="all"></i>
          </div>
          <span>
            <b>3h</b>
          </span>
        </div>
        <p>
          The controllers worked <strong>4 hours</strong> in total. Their shifts overlapped for an
          hour, so Oakland Center earned <strong>3 hours</strong> toward Iron Mic.
        </p>
      </div>
      <details>
        <summary>What counts as a session?</summary>
        <p>
          A controller session tracks one person on one primary position. A position session tracks
          how long that position stays staffed, even through a handoff. A callsign session groups
          positions with the same prefix and suffix, like <code>OAK_CTR</code>.
        </p>
      </details>
      <details>
        <summary>What if I disconnect or switch positions?</summary>
        <p>
          If a feed update shows you missing or inactive, your session ends at that update. A new
          login or a change of primary position starts another session. The callsign group can stay
          staffed throughout if another controller is working it.
        </p>
      </details>
      <details>
        <summary>How does Iron Mic uptime work?</summary>
        <p>
          We divide staffed time by the time elapsed in the UTC month. A callsign staffed for 12 of
          the first 48 hours has 25% uptime. Once the month ends, the denominator is the entire
          month. Sessions spanning midnight on the first are split at that boundary for scoring.
        </p>
      </details>
      <details>
        <summary>Why can Unwrapped totals differ?</summary>
        <p>
          The yearly review uses a published snapshot. During the year it updates daily through the
          cutoff printed on the report. Live standings can include newer sessions. Controller totals
          exclude observer and ATIS time, and credit the area where the controller worked.
        </p>
      </details>
    </section>
  );
}
