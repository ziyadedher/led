import type { DiodeProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["anode","pos"],
  pin2: ["cathode","neg"]
} as const

export const SS34 = (props: DiodeProps) => {
  const { name = "D1", ...restProps } = props

  return (
    <diode
      name={name}
      pinLabels={pinLabels}
      supplierPartNumbers={{
  "jlcpcb": [
    "C7420365"
  ]
}}
      manufacturerPartNumber="SS34"
      footprint="diode_p4.3mm_pw1.8mm_ph1.62mm_rounded0_cyw6.6mm_cyh3.13mm_anodepin1"
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C7420365.obj?uuid=a209b98e083b48eb9cc677d4e4ff8b29",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C7420365.step?uuid=a209b98e083b48eb9cc677d4e4ff8b29",
        pcbRotationOffset: 180,
        modelOriginPosition: { x: -0.000012700000070253736, y: -0.000012700000070253736, z: -1.1 },
      }}
      {...restProps}
    />
  )
}