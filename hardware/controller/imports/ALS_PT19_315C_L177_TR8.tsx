import type { ChipProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["C"],
  pin2: ["E"]
} as const

export const ALS_PT19_315C_L177_TR8 = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={pinLabels}
      symbol={
        <symbol>
          <schematicpath points={[{"x":-0.18,"y":0.04},{"x":-0.22,"y":0.12},{"x":-0.26,"y":0.08},{"x":-0.18,"y":0.04}]} strokeColor="#880000" isFilled fillColor="#880000" />
          <schematicpath points={[{"x":-0.26,"y":-0.04},{"x":-0.3,"y":0.04},{"x":-0.34,"y":0},{"x":-0.26,"y":-0.04}]} strokeColor="#880000" isFilled fillColor="#880000" />
          <schematicpath points={[{"x":-0.32,"y":0.18},{"x":-0.18,"y":0.04}]} strokeColor="#880000" />
          <schematicpath points={[{"x":-0.4,"y":0.1},{"x":-0.26,"y":-0.04}]} strokeColor="#880000" />
          <schematicpath points={[{"x":0.1,"y":-0.2},{"x":0.04,"y":-0.1},{"x":-0.02,"y":-0.18},{"x":0.1,"y":-0.2}]} strokeColor="#880000" isFilled fillColor="#880000" />
          <schematicpath points={[{"x":-0.1,"y":0.18},{"x":-0.1,"y":-0.18}]} strokeColor="#880000" />
          <schematicpath points={[{"x":-0.1,"y":-0.06},{"x":0.1,"y":-0.2}]} strokeColor="#880000" />
          <schematicpath points={[{"x":0.1,"y":0.2},{"x":-0.1,"y":0.06}]} strokeColor="#880000" />
          <port name="pin2" pinNumber={2} aliases={["E"]} direction="down" schX={0.1} schY={-0.4} schStemLength={0.2} />
          <port name="pin1" pinNumber={1} aliases={["C"]} direction="up" schX={0.1} schY={0.4} schStemLength={0.2} />
          <schematictext schX={-0.14} schY={0.62} text="{NAME}" fontSize={0.2} anchor="bottom_center" />
        </symbol>
      }
      supplierPartNumbers={{
  "jlcpcb": [
    "C146233"
  ]
}}
      manufacturerPartNumber="ALS-PT19-315C/L177/TR8"
      footprint="smdpads2_p1.5001mm_pw0.8mm_ph0.8mm_cyw2.8001mm_cyh1.3mm"
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C146233.obj?uuid=f37b9d55c59541d189991d4663e328a3",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C146233.step?uuid=f37b9d55c59541d189991d4663e328a3",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: 0, y: 0, z: 0 },
      }}
      {...props}
    />
  )
}