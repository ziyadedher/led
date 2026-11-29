/**
 * LED panel controller, rev 0.1 (draft).
 *
 * Plugs straight onto a 64x64 HUB75 panel's input header (female 2x8 on the
 * bottom side), drives it from an ESP32-S3 through 5V level shifters, and
 * carries the panel's physical controls: magnetic knob (AS5600 under the knob
 * shaft), toggle switch, ambient light sensor, accelerometer.
 *
 * Power: 5V DC screw terminal (passes straight through to a second terminal
 * for the panel's power cable) and/or USB-C (logic only, for flashing/logs).
 *
 * The HUB75 GPIO map matches the ESP32-S3-DevKitC prototype wiring so one
 * firmware pin profile covers both.
 */
import { AMS1117_3_3 } from "./imports/AMS1117_3_3"
import { ESP32_S3_WROOM_1_N16R8 } from "./imports/ESP32_S3_WROOM_1_N16R8"
import { SN74AHCT245PWR } from "./imports/SN74AHCT245PWR"
import { USBLC6_2SC6 } from "./imports/USBLC6_2SC6"
import { LIS3DHTR } from "./imports/LIS3DHTR"
import { ALS_PT19_315C_L177_TR8 } from "./imports/ALS_PT19_315C_L177_TR8"
import { TS_1187A_B_A_B } from "./imports/TS_1187A_B_A_B"
import { KF301_5_0_2P } from "./imports/KF301_5_0_2P"
import { SMBJ5_0A } from "./imports/SMBJ5_0A"
import { SS34 } from "./imports/SS34"
import { A_0603L050YR } from "./imports/A_0603L050YR"
import { SM04B_SRSS_TB_LF__SN_ } from "./imports/SM04B_SRSS_TB_LF__SN_"
import { S2B_PH_K_S_LF__SN_ } from "./imports/S2B_PH_K_S_LF__SN_"
import { TYPE_C_31_M_12 } from "./imports/TYPE_C_31_M_12"

// ---- Pin map (single source of truth; the firmware's pin profile must match) ----
export const GPIO = {
  hub75: {
    R1: "IO4", G1: "IO5", B1: "IO6", R2: "IO7", G2: "IO15", B2: "IO16",
    A: "IO17", B: "IO18", C: "IO8", D: "IO9", E: "IO10",
    CLK: "IO11", LAT: "IO12", OE: "IO13",
  },
  i2cSda: "IO47",
  i2cScl: "IO21",
  ambientLight: "IO1", // ADC1_CH0
  toggle: "IO14",
  v5Sense: "IO39",
  statusLed: "IO38",
  accelInt: "IO40",
} as const

type HubSig = keyof typeof GPIO.hub75
// Standard HUB75 2x8 pinout (pins 4 and 16 are GND).
const HUB75_PIN: Record<HubSig, number> = {
  R1: 1, G1: 2, B1: 3, R2: 5, G2: 6, B2: 7, E: 8,
  A: 9, B: 10, C: 11, D: 12, CLK: 13, LAT: 14, OE: 15,
}
// Which level-shifter channel carries each signal.
const SHIFT: Record<HubSig, ["U3" | "U4", number]> = {
  R1: ["U3", 1], G1: ["U3", 2], B1: ["U3", 3], R2: ["U3", 4],
  G2: ["U3", 5], B2: ["U3", 6], E: ["U3", 7], A: ["U3", 8],
  B: ["U4", 1], C: ["U4", 2], D: ["U4", 3], CLK: ["U4", 4], LAT: ["U4", 5], OE: ["U4", 6],
}

const cap = (name: string, capacitance: string, lcsc: string, a: string, b: string, x: number, y: number, footprint = "0402", maxLen = 5) => (
  <>
    <capacitor name={name} capacitance={capacitance} footprint={footprint} supplierPartNumbers={{ jlcpcb: [lcsc] }} pcbX={x} pcbY={y} maxDecouplingTraceLength={maxLen} />
    <trace from={`.${name} > .pin1`} to={a} />
    <trace from={`.${name} > .pin2`} to={b} />
  </>
)
const res = (name: string, resistance: string, lcsc: string, a: string, b: string, x: number, y: number, rot = 0) => (
  <>
    <resistor name={name} resistance={resistance} footprint="0402" supplierPartNumbers={{ jlcpcb: [lcsc] }} pcbX={x} pcbY={y} pcbRotation={rot} />
    <trace from={`.${name} > .pin1`} to={a} />
    <trace from={`.${name} > .pin2`} to={b} />
  </>
)
// JLCPCB basic-part numbers for passives.
const R10K = "C25744", R5K1 = "C25905", R4K7 = "C25900", R1K = "C11702", R20K = "C25765"
const C100N = "C1525", C1U = "C52923", C10U = "C15850", C22U = "C45783"

export default () => (
  <board
    width="60mm" height="45mm" layers={2} routeRemaining={false}
    minTraceWidth="0.2mm" minTraceToHoleEdgeClearance="0.25mm"
    minTraceToPadEdgeClearance="0.2mm" minViaEdgeToPadEdgeClearance="0.25mm" minViaHoleEdgeToViaHoleEdgeClearance="0.6mm"
  >
    {/* ESP32 antenna sits on the left board edge; no copper under it on either layer. */}
    <keepout shape="rect" layers={["top", "bottom"]} allowPlacements excludeRefs={[".U2"]} pcbX={-26.6} pcbY={10} width="6.8mm" height="20mm" />
    <copperpour connectsTo="net.GND" layer="top" clearance="0.25mm" />
    <copperpour connectsTo="net.GND" layer="bottom" clearance="0.25mm" />
    <hole name="H1" diameter="2.7mm" pcbX={27} pcbY={-19.5} />
    <hole name="H2" diameter="2.7mm" pcbX={-27} pcbY={-19.5} />
    <hole name="H3" diameter="2.7mm" pcbX={27} pcbY={19.5} />

    {/* ---------------- Power ---------------- */}
    {/* J3: 5V DC in. J4: the same rail out to the panel's power cable (high current, direct). */}
    <KF301_5_0_2P name="J3" pcbX={25} pcbY={1} pcbRotation={-90} />
    <KF301_5_0_2P name="J4" pcbX={25} pcbY={-12.5} pcbRotation={-90} />
    <trace from="J3.pin1" to="J4.pin1" thickness="2mm" />
    <trace from="J3.pin2" to="J4.pin2" thickness="2mm" />
    <trace from="J3.pin1" to="net.V5_IN" thickness="1mm" />
    <trace from="J3.pin2" to="net.GND" thickness="1mm" />
    <SMBJ5_0A name="D1" pcbX={16} pcbY={-9} pcbRotation={90} />
    <trace from="D1.K" to="net.V5_IN" />
    <trace from="D1.A" to="net.GND" />
    {/* Either source feeds the logic rail through a Schottky, so DC and USB never back-feed each other. */}
    <SS34 name="D2" pcbX={16} pcbY={-2} />
    <trace from="D2.anode" to="net.V5_IN" thickness="0.6mm" />
    <trace from="D2.cathode" to="net.V5_SYS" thickness="0.6mm" />

    {/* USB-C: logic power + native USB (flashing, logs). */}
    <TYPE_C_31_M_12 name="J1" pcbX={24.3} pcbY={12} pcbRotation={90} />
    <trace from="J1.VBUS1" to="net.VBUS" />
    <trace from="J1.VBUS2" to="net.VBUS" />
    <trace from="J1.GND1" to="net.GND" />
    <trace from="J1.GND2" to="net.GND" />
    <trace from="J1.EH1" to="net.GND" />
    <trace from="J1.EH2" to="net.GND" />
    <trace from="J1.EH3" to="net.GND" />
    <trace from="J1.EH4" to="net.GND" />
    <trace from="J1.DP1" to="net.USB_DP" />
    <trace from="J1.DP2" to="net.USB_DP" />
    <trace from="J1.DN1" to="net.USB_DM" />
    <trace from="J1.DN2" to="net.USB_DM" />
    {res("R1", "5.1k", R5K1, "J1.CC1", "net.GND", 19, 14, 90)}
    {res("R2", "5.1k", R5K1, "J1.CC2", "net.GND", 19, 8, 90)}
    <USBLC6_2SC6 name="U5" pcbX={15} pcbY={10} />
    <trace from="U5.pin1" to="net.USB_DM" />
    <trace from="U5.pin6" to="net.USB_DM" />
    <trace from="U5.pin3" to="net.USB_DP" />
    <trace from="U5.pin4" to="net.USB_DP" />
    <trace from="U5.pin2" to="net.GND" />
    <trace from="U5.pin5" to="net.VBUS" />
    <A_0603L050YR name="F1" pcbX={15} pcbY={16} />
    <trace from="F1.pin1" to="net.VBUS" />
    <trace from="F1.pin2" to="net.VBUS_F" />
    <SS34 name="D3" pcbX={10} pcbY={15} />
    <trace from="D3.anode" to="net.VBUS_F" />
    <trace from="D3.cathode" to="net.V5_SYS" />

    {/* 3V3 LDO. */}
    <AMS1117_3_3 name="U1" pcbX={8} pcbY={2} />
    <trace from="U1.VIN" to="net.V5_SYS" thickness="0.6mm" />
    <trace from="U1.VOUT1" to="net.V3_3" thickness="0.6mm" />
    <trace from="U1.VOUT2" to="net.V3_3" />
    <trace from="U1.GND" to="net.GND" />
    {cap("C1", "10uF", C10U, "net.V5_SYS", "net.GND", 12, 7, "0805", 12)}
    {cap("C2", "22uF", C22U, "net.V3_3", "net.GND", 3, 7, "0805", 12)}
    {/* V5_IN presence sense for firmware: 10k/20k divider puts 5V at 3.33V (a solid digital high;
        IO39 has no ADC). 5.25V worst case is 3.5V, inside the 3.6V abs max. */}
    {res("R3", "10k", R10K, "net.V5_IN", "net.V5_SENSE", 18, -14)}
    {res("R4", "20k", R20K, "net.V5_SENSE", "net.GND", 14, -14)}
    <trace from="net.V5_SENSE" to={`U2.${GPIO.v5Sense}`} />

    {/* ---------------- MCU ---------------- */}
    <ESP32_S3_WROOM_1_N16R8 name="U2" pcbX={-13.2} pcbY={10} pcbRotation={90} />
    <trace from="U2.3V3" to="net.V3_3" thickness="0.5mm" />
    <trace from="U2.GND1" to="net.GND" />
    <trace from="U2.GND2" to="net.GND" />
    <trace from="U2.GND3" to="net.GND" />
    {cap("C3", "22uF", C22U, "net.V3_3", "net.GND", -0.5, 3, "0805", 12)}
    {cap("C4", "100nF", C100N, "net.V3_3", "net.GND", -1, 6.5)}
    <trace from="U2.IO20" to="net.USB_DP" />
    <trace from="U2.IO19" to="net.USB_DM" />
    {/* EN: RC power-on reset + RESET button. IO0: BOOT button. */}
    {res("R5", "10k", R10K, "net.V3_3", "net.EN", 1, 14)}
    {cap("C5", "1uF", C1U, "net.EN", "net.GND", 1, 11)}
    <trace from="U2.EN" to="net.EN" />
    {res("R6", "10k", R10K, "net.V3_3", "net.BOOT", -1, 17)}
    <trace from="U2.IO0" to="net.BOOT" />
    <TS_1187A_B_A_B name="SW1" pcbX={13.5} pcbY={19.5} />
    {/* Diagonal pins (A, D) are always on opposite contacts whichever pairs are joined inside. */}
    <trace from="SW1.A" to="net.EN" />
    <trace from="SW1.D" to="net.GND" />
    <TS_1187A_B_A_B name="SW2" pcbX={5} pcbY={19.5} />
    {/* Diagonal pins (A, D) are always on opposite contacts whichever pairs are joined inside. */}
    <trace from="SW2.A" to="net.BOOT" />
    <trace from="SW2.D" to="net.GND" />
    {/* C72043: KT-0603G green (JLC basic). Check the cathode mark against the CPL preview at order time. */}
    <led name="LED1" color="green" footprint="0603" supplierPartNumbers={{ jlcpcb: ["C72043"] }} pcbX={-8} pcbY={-2} />
    {res("R7", "1k", R1K, `U2.${GPIO.statusLed}`, "LED1.anode", -4, -2)}
    <trace from="LED1.cathode" to="net.GND" />

    {/* ---------------- HUB75 ---------------- */}
    {/* 74AHCT245: TTL-threshold inputs accept 3.3V, outputs swing to the panel's 5V. Powered from V5_IN
        (panel supply); firmware holds HUB75 pins low unless V5_SENSE is high. */}
    <SN74AHCT245PWR name="U3" pcbX={-15} pcbY={-9} />
    <SN74AHCT245PWR name="U4" pcbX={-4} pcbY={-9} />
    {(["U3", "U4"] as const).map((u) => (
      <>
        <trace from={`${u}.VCC`} to="net.V5_IN" />
        <trace from={`${u}.GND`} to="net.GND" />
        <trace from={`${u}.DIR`} to="net.V5_IN" />
        <trace from={`${u}.N_OE`} to="net.GND" />
      </>
    ))}
    {cap("C6", "100nF", C100N, "U3.VCC", "net.GND", -13, -4.5)}
    {cap("C7", "100nF", C100N, "U4.VCC", "net.GND", -2, -4.5)}
    {/* Unused U4 inputs tied low. */}
    <trace from="U4.A7" to="net.GND" />
    <trace from="U4.A8" to="net.GND" />
    {/* 2x8 female socket on the bottom side: the board plugs straight onto the panel's input header. */}
    <pinheader name="J2" pinCount={16} doubleRow gender="female" pitch="2.54mm" layer="bottom" pcbX={-9} pcbY={-18} />
    <trace from="J2.pin4" to="net.GND" />
    <trace from="J2.pin16" to="net.GND" />
    {(Object.keys(GPIO.hub75) as HubSig[]).map((sig) => {
      const [u, ch] = SHIFT[sig]
      return (
        <>
          <trace from={`U2.${GPIO.hub75[sig]}`} to={`${u}.A${ch}`} />
          <trace from={`${u}.B${ch}`} to={`J2.pin${HUB75_PIN[sig]}`} />
        </>
      )
    })}
    {/* Keep the panel blanked while the ESP32 boots: its pins float until firmware runs, and the
        shifter would pass that through. Pull OE high on the 3.3V input side instead. */}
    {res("R8", "10k", R10K, `U4.A${SHIFT.OE[1]}`, "net.V3_3", -20, -11, 90)}

    {/* ---------------- Controls & sensors ---------------- */}
    {res("R9", "4.7k", R4K7, "net.V3_3", "net.SDA", 2, -1)}
    {res("R10", "4.7k", R4K7, "net.V3_3", "net.SCL", 2, 1)}
    <trace from={`U2.${GPIO.i2cSda}`} to="net.SDA" />
    <trace from={`U2.${GPIO.i2cScl}`} to="net.SCL" />

    {/* AS5600(L) magnetic angle sensor; the case's knob shaft carries a diametric magnet right above it.
        Not stocked for JLCPCB assembly: hand-solder (owner has AS5600L parts) or consign. */}
    <chip
      name="U6" footprint="soic8" manufacturerPartNumber="AS5600L-ASOM"
      pinLabels={{ pin1: "VDD5V", pin2: "VDD3V3", pin3: "OUT", pin4: "GND", pin5: "PGO", pin6: "SDA", pin7: "SCL", pin8: "DIR" }}
      pcbX={8} pcbY={-8}
      doNotPlace
    />
    <trace from="U6.VDD5V" to="net.V3_3" />
    <trace from="U6.VDD3V3" to="net.V3_3" />
    <trace from="U6.GND" to="net.GND" />
    <trace from="U6.DIR" to="net.GND" />
    <trace from="U6.SDA" to="net.SDA" />
    <trace from="U6.SCL" to="net.SCL" />
    {/* Datasheet: 100nF on VDD5V and 1uF on VDD3V3 (both tied to 3V3 for 3.3V operation). */}
    {cap("C8", "100nF", C100N, "U6.VDD5V", "net.GND", 12, -8)}
    {cap("C10", "1uF", C1U, "U6.VDD3V3", "net.GND", 12, -10.5)}

    {/* LIS3DH accelerometer (I2C addr 0x18): tilt-reactive sims. */}
    <LIS3DHTR name="U7" pcbX={-24} pcbY={-6} />
    <trace from="U7.VDD" to="net.V3_3" />
    <trace from="U7.VDD_IO" to="net.V3_3" />
    <trace from="U7.CS" to="net.V3_3" />
    <trace from="U7.GND1" to="net.GND" />
    <trace from="U7.GND2" to="net.GND" />
    <trace from="U7.RES" to="net.GND" />
    <trace from="U7.SA0" to="net.GND" />
    <trace from="U7.SCL" to="net.SCL" />
    <trace from="U7.SDA" to="net.SDA" />
    <trace from="U7.INT1" to={`U2.${GPIO.accelInt}`} />
    {cap("C9", "100nF", C100N, "U7.VDD", "net.GND", -27.5, -6)}

    {/* Ambient light (phototransistor -> ADC) for auto-brightness. Needs a window in the case. */}
    <ALS_PT19_315C_L177_TR8 name="Q1" pcbX={-27} pcbY={-14} />
    <trace from="Q1.C" to="net.V3_3" />
    <trace from="Q1.E" to="net.ALS" />
    {res("R11", "10k", R10K, "net.ALS", "net.GND", -26, -10)}
    <trace from="net.ALS" to={`U2.${GPIO.ambientLight}`} />

    {/* Toggle switch (JST-PH 2P, active low). The AS5600 knob is the dimmer; a pot can go on Qwiic later. */}
    <S2B_PH_K_S_LF__SN_ name="J5" pcbX={5.5} pcbY={-15.9} pcbRotation={180} />
    <trace from="J5.pin1" to="net.TOGGLE" />
    <trace from="J5.pin2" to="net.GND" />
    <trace from="net.TOGGLE" to={`U2.${GPIO.toggle}`} />
    {res("R12", "10k", R10K, "net.V3_3", "net.TOGGLE", 3, -12)}

    {/* STEMMA QT / Qwiic I2C expansion. */}
    <SM04B_SRSS_TB_LF__SN_ name="J7" pcbX={14} pcbY={-19.3} pcbRotation={180} />
    <trace from="J7.pin1" to="net.GND" />
    <trace from="J7.pin2" to="net.V3_3" />
    <trace from="J7.pin3" to="net.SDA" />
    <trace from="J7.pin4" to="net.SCL" />
  </board>
)
