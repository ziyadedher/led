/**
 * LED panel controls board, rev 0.1 (draft).
 *
 * Mounts flat against the inside of the case's side wall with everything
 * pointing out through it: an EC11 rotary encoder with push switch (the
 * dimmer; press to click), a sub-miniature toggle switch, and an ambient
 * light sensor behind a small window. The encoder and toggle bushings pass
 * through the wall and their nuts clamp the board to it; two M3 holes take
 * screws into bosses as well.
 *
 * One 8-way JST-SH cable (J1) goes to the controller board's J5. Pull-ups
 * and debounce capacitors are on the controller, so this board is just
 * switches to GND plus the light sensor.
 *
 * Coordinates: origin at the board centre, +y toward the cable edge. The
 * positions the case needs (shaft, lever, sensor, holes) are written to
 * out/controls-positions.json by check.sh.
 */
import { EC11E18244AU } from "./imports/EC11E18244AU"
import { A_2MS1T1B1M1QES_5 } from "./imports/A_2MS1T1B1M1QES_5"
import { ALS_PT19_315C_L177_TR8 } from "./imports/ALS_PT19_315C_L177_TR8"
import { SM08B_SRSS_TB_LF__SN_ } from "./imports/SM08B_SRSS_TB_LF__SN_"

// Positions the case model depends on (mm, board centre origin).
export const LAYOUT = {
  board: { width: 50, height: 20 },
  holes: [{ x: -21.5, y: 0 }, { x: 21.5, y: 0 }],
  encoder: { x: -9, y: 0 },
  toggle: { x: 4, y: 0 },
  lightSensor: { x: 10, y: -5 },
} as const

export default () => (
  <board width={`${LAYOUT.board.width}mm`} height={`${LAYOUT.board.height}mm`} layers={2} routeRemaining={false}
    minTraceWidth="0.2mm" minTraceToHoleEdgeClearance="0.25mm"
    minTraceToPadEdgeClearance="0.2mm" minViaEdgeToPadEdgeClearance="0.25mm" minViaHoleEdgeToViaHoleEdgeClearance="0.6mm"
  >
    <copperpour connectsTo="net.GND" layer="top" clearance="0.25mm" />
    <copperpour connectsTo="net.GND" layer="bottom" clearance="0.25mm" />
    {LAYOUT.holes.map((h, i) => (
      <hole key={i} name={`H${i + 1}`} diameter="3.2mm" pcbX={h.x} pcbY={h.y} />
    ))}

    {/* EC11 encoder with push switch. A/B are the quadrature pair, C their common;
        D/E the push switch. Mounting tabs to GND. Shaft at the footprint origin. */}
    <EC11E18244AU name="SW1" pcbX={LAYOUT.encoder.x} pcbY={LAYOUT.encoder.y} pcbRotation={90} />
    <trace from="SW1.A" to="net.ENC_A" />
    <trace from="SW1.B" to="net.ENC_B" />
    <trace from="SW1.C" to="net.GND" />
    <trace from="SW1.D" to="net.ENC_SW" />
    <trace from="SW1.E" to="net.GND" />
    <trace from="SW1.pin6" to="net.GND" />
    <trace from="SW1.pin7" to="net.GND" />

    {/* Sub-miniature SPDT toggle (M6 bushing): common (pin 2) to GND, one throw to TOGGLE. */}
    <A_2MS1T1B1M1QES_5 name="SW2" pcbX={LAYOUT.toggle.x} pcbY={LAYOUT.toggle.y} />
    <trace from="SW2.pin2" to="net.GND" />
    <trace from="SW2.pin1" to="net.TOGGLE" />

    {/* Ambient light: phototransistor into a 10k load; the voltage across it rises with light. */}
    <ALS_PT19_315C_L177_TR8 name="Q1" pcbX={LAYOUT.lightSensor.x} pcbY={LAYOUT.lightSensor.y} />
    <trace from="Q1.C" to="net.V3_3" />
    <trace from="Q1.E" to="net.ALS" />
    <resistor name="R1" resistance="10k" footprint="0402" supplierPartNumbers={{ jlcpcb: ["C25744"] }} pcbX={13} pcbY={-5} pcbRotation={90} />
    <trace from=".R1 > .pin1" to="net.ALS" />
    <trace from=".R1 > .pin2" to="net.GND" />
    <capacitor name="C1" capacitance="100nF" footprint="0402" supplierPartNumbers={{ jlcpcb: ["C1525"] }} pcbX={16} pcbY={-5} pcbRotation={90} />
    <trace from=".C1 > .pin1" to="net.V3_3" />
    <trace from=".C1 > .pin2" to="net.GND" />

    {/* Cable to the controller's J5 (same pin order). Opening faces the +y board edge. */}
    <SM08B_SRSS_TB_LF__SN_ name="J1" pcbX={13} pcbY={6.7} pcbRotation={180} />
    <trace from="J1.pin1" to="net.V3_3" />
    <trace from="J1.pin2" to="net.GND" />
    <trace from="J1.pin3" to="net.ENC_A" />
    <trace from="J1.pin4" to="net.ENC_B" />
    <trace from="J1.pin5" to="net.ENC_SW" />
    <trace from="J1.pin6" to="net.TOGGLE" />
    <trace from="J1.pin7" to="net.ALS" />
    <trace from="J1.pin8" to="net.CTRL_SPARE" />
    <trace from="J1.pin9" to="net.GND" />
    <trace from="J1.pin10" to="net.GND" />
    {/* Spare line from the controller, brought out to a through-hole pad (with a GND pad
        beside it) for a future indicator LED or button. */}
    <pinheader name="TP1" pinCount={2} pitch="2.54mm" pcbX={2.8} pcbY={7.5} />
    <trace from="TP1.pin1" to="net.CTRL_SPARE" />
    <trace from="TP1.pin2" to="net.GND" />
  </board>
)
