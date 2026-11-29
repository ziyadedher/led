export type Json =
  | string
  | number
  | boolean
  | null
  | { [key: string]: Json | undefined }
  | Json[];

export type Database = {
  public: {
    Tables: {
      entries: {
        Row: {
          created_at: string;
          data: Json;
          id: string;
          order: number;
          panel_id: string;
        };
        Insert: {
          created_at?: string;
          data: Json;
          id?: string;
          order?: number;
          panel_id: string;
        };
        Update: {
          created_at?: string;
          data?: Json;
          id?: string;
          order?: number;
          panel_id?: string;
        };
        Relationships: [
          {
            foreignKeyName: "public_entries_panel_id_fkey";
            columns: ["panel_id"];
            isOneToOne: false;
            referencedRelation: "panels";
            referencedColumns: ["id"];
          },
        ];
      };
      panels: {
        Row: {
          brightness: number;
          timezone: string | null;
          created_at: string;
          description: string;
          driver_version: string | null;
          flash: Json;
          id: string;
          is_off: boolean;
          is_paused: boolean;
          last_seen: string;
          last_updated: string;
          mode: string;
          mode_config: Json;
          name: string;
          scroll: number;
        };
        Insert: {
          brightness?: number;
          timezone?: string | null;
          created_at?: string;
          description?: string;
          driver_version?: string | null;
          flash: Json;
          id?: string;
          is_off?: boolean;
          is_paused?: boolean;
          last_seen?: string;
          last_updated?: string;
          mode?: string;
          mode_config?: Json;
          name?: string;
          scroll?: number;
        };
        Update: {
          brightness?: number;
          timezone?: string | null;
          created_at?: string;
          description?: string;
          driver_version?: string | null;
          flash?: Json;
          id?: string;
          is_off?: boolean;
          is_paused?: boolean;
          last_seen?: string;
          last_updated?: string;
          mode?: string;
          mode_config?: Json;
          name?: string;
          scroll?: number;
        };
        Relationships: [];
      };
    };
    Views: {
      [_ in never]: never;
    };
    Functions: {
      [_ in never]: never;
    };
    Enums: {
      [_ in never]: never;
    };
    CompositeTypes: {
      [_ in never]: never;
    };
  };
};

type PublicSchema = Database[Extract<keyof Database, "public">];

export type Tables<
  PublicTableNameOrOptions extends
    | keyof (PublicSchema["Tables"] & PublicSchema["Views"])
    | { schema: keyof Database },
  TableName extends PublicTableNameOrOptions extends { schema: keyof Database }
    ? keyof (Database[PublicTableNameOrOptions["schema"]]["Tables"] &
        Database[PublicTableNameOrOptions["schema"]]["Views"])
    : never = never,
> = PublicTableNameOrOptions extends { schema: keyof Database }
  ? (Database[PublicTableNameOrOptions["schema"]]["Tables"] &
      Database[PublicTableNameOrOptions["schema"]]["Views"])[TableName] extends {
      Row: infer R;
    }
    ? R
    : never
  : PublicTableNameOrOptions extends keyof (PublicSchema["Tables"] &
        PublicSchema["Views"])
    ? (PublicSchema["Tables"] &
        PublicSchema["Views"])[PublicTableNameOrOptions] extends {
        Row: infer R;
      }
      ? R
      : never
    : never;

export type TablesInsert<
  PublicTableNameOrOptions extends
    | keyof PublicSchema["Tables"]
    | { schema: keyof Database },
  TableName extends PublicTableNameOrOptions extends { schema: keyof Database }
    ? keyof Database[PublicTableNameOrOptions["schema"]]["Tables"]
    : never = never,
> = PublicTableNameOrOptions extends { schema: keyof Database }
  ? Database[PublicTableNameOrOptions["schema"]]["Tables"][TableName] extends {
      Insert: infer I;
    }
    ? I
    : never
  : PublicTableNameOrOptions extends keyof PublicSchema["Tables"]
    ? PublicSchema["Tables"][PublicTableNameOrOptions] extends {
        Insert: infer I;
      }
      ? I
      : never
    : never;

export type TablesUpdate<
  PublicTableNameOrOptions extends
    | keyof PublicSchema["Tables"]
    | { schema: keyof Database },
  TableName extends PublicTableNameOrOptions extends { schema: keyof Database }
    ? keyof Database[PublicTableNameOrOptions["schema"]]["Tables"]
    : never = never,
> = PublicTableNameOrOptions extends { schema: keyof Database }
  ? Database[PublicTableNameOrOptions["schema"]]["Tables"][TableName] extends {
      Update: infer U;
    }
    ? U
    : never
  : PublicTableNameOrOptions extends keyof PublicSchema["Tables"]
    ? PublicSchema["Tables"][PublicTableNameOrOptions] extends {
        Update: infer U;
      }
      ? U
      : never
    : never;

export type Enums<
  PublicEnumNameOrOptions extends
    | keyof PublicSchema["Enums"]
    | { schema: keyof Database },
  EnumName extends PublicEnumNameOrOptions extends { schema: keyof Database }
    ? keyof Database[PublicEnumNameOrOptions["schema"]]["Enums"]
    : never = never,
> = PublicEnumNameOrOptions extends { schema: keyof Database }
  ? Database[PublicEnumNameOrOptions["schema"]]["Enums"][EnumName]
  : PublicEnumNameOrOptions extends keyof PublicSchema["Enums"]
    ? PublicSchema["Enums"][PublicEnumNameOrOptions]
    : never;
